// Live sync run (S9/U19): a pure reducer over sync://progress and
// sync://done events plus clock ticks. Time comes in on each action (an
// injected clock), so a missed done event cannot leave "Syncing" stuck:
// after `staleMs` without an event the run is marked stalled.
//
// Robust to: duplicate progress (idempotent per org), out-of-order progress
// within a run (the count never goes backwards), n > N, NaN, unknown error
// codes. The backend sends each run's progress in order and then its done
// once (run_sync_with), so a progress after a done always starts a new run.
//
// Phases (#56): a run does per-org Discovery, then PR Detail in batches.
// Detail events carry org "" and count batches, so they never touch the
// per-org fields (seen/done/total/failed); they feed `detail` instead. A
// payload without `phase` (written before phases existed) is Discovery.
//
// Sweep (#57): the closure sweep runs after detail, about every ten minutes,
// in batches with org "". Its progress feeds `sweep`, never the per-org
// fields; done's sweep_* fields give an extra line only when sweep_ran is
// true, so payloads without them render exactly as before. detail_error and
// sweep_error render only as an allow-listed code (pill's code table) or
// "Unknown", never as backend text.
import { asArray, code, finite, isObj, localHhMm, phaseKey, safeTime } from "./pill";

export const DEFAULT_STALE_MS = 5 * 60_000;

const LOGIN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;
const MAX_ORGS = 100_000;

export interface OrgResult {
  org: string;
  ok: boolean;
  prs: number;
  /** Typed code, "Unknown" for an unrecognised one, null when ok. */
  error: string | null;
}

/** Detail-phase progress (batches, not orgs). */
export interface DetailProgress {
  done: number;
  total: number | null;
  failed: number;
}

/** What the done event says about the closure sweep; null unless
 *  sweep_ran is true. */
export interface SweepResult {
  closed: number;
  unverifiable: number;
  error: string | null;
}

/** What the done event says about the detail phase; null for a payload
 *  without detail fields (an old payload). */
export interface DetailResult {
  prs: number;
  error: string | null;
}

export interface SyncRunState {
  phase: "idle" | "syncing" | "done" | "stalled";
  done: number;
  total: number | null;
  failed: number;
  /** Orgs seen in this run's progress events. */
  seen: string[];
  /** Detail-phase progress of this run; null until a Detail event arrives. */
  detail: DetailProgress | null;
  /** Sweep progress of this run (batches); null until a Sweep event arrives. */
  sweep?: DetailProgress | null;
  lastEventAt: number | null;
  startedAt: number | null;
  /** Set when phase is "done". */
  result: {
    ok: boolean;
    error: string | null;
    finishedAt: number | null;
    orgs: OrgResult[];
    detail?: DetailResult | null;
    sweep?: SweepResult | null;
  } | null;
  /** When the last done arrived. */
  doneAt: number | null;
}

export type SyncRunAction =
  | { type: "progress"; payload: unknown; at: number }
  | { type: "done"; payload: unknown; at: number }
  | { type: "tick"; at: number; staleMs?: number };

export const initialSyncRun: SyncRunState = {
  phase: "idle",
  done: 0,
  total: null,
  failed: 0,
  seen: [],
  detail: null,
  lastEventAt: null,
  startedAt: null,
  result: null,
  doneAt: null,
};

function orgName(v: unknown): string {
  return typeof v === "string" && LOGIN.test(v) ? v : "(unnamed org)";
}


function count(v: unknown): number | null {
  const n = finite(v);
  return n === null || n < 0 ? null : Math.floor(n);
}

function errCode(v: unknown): string | null {
  if (v === null || v === undefined) return null;
  return code(v) ?? "Unknown";
}

function isoMs(v: unknown): number | null {
  if (typeof v !== "string") return null;
  const ms = Date.parse(v);
  return Number.isFinite(ms) ? ms : null;
}

export function syncRunReducer(state: SyncRunState, action: SyncRunAction): SyncRunState {
  try {
    return reduce(isObj(state) ? state : initialSyncRun, action);
  } catch {
    return state ?? initialSyncRun;
  }
}

function reduce(s: SyncRunState, a: SyncRunAction): SyncRunState {
  if (!isObj(a)) return s;
  const at = finite(a.at);
  if (at === null) return s;

  if (a.type === "tick") {
    if (s.phase === "syncing" && s.lastEventAt !== null && at - s.lastEventAt >= staleMsOf(a)) {
      return { ...s, phase: "stalled" };
    }
    return s;
  }

  const p = isObj(a.payload) ? a.payload : null;
  if (!p) return s;

  if (a.type === "progress") {
    const fresh = s.phase !== "syncing" && s.phase !== "stalled";
    // A progress after a done (or before any run) starts a fresh run.
    const prev = fresh ? { ...initialSyncRun, startedAt: at } : s;
    // Absent or null phase reads as Discovery (old payloads); an
    // unrecognised one only refreshes liveness.
    const phase = phaseKey(p.phase);
    if (phase === "Unknown") return { ...prev, phase: "syncing", lastEventAt: at, result: null };
    if (phase === "Detail") return { ...prev, phase: "syncing", detail: detailStep(prev.detail, p), lastEventAt: at, result: null };
    if (phase === "Sweep") return { ...prev, phase: "syncing", sweep: detailStep(prev.sweep ?? null, p), lastEventAt: at, result: null };
    const org = orgName(p.org);
    const totalIn = count(p.total);
    const total = totalIn !== null && totalIn > 0 && totalIn <= MAX_ORGS ? totalIn : prev.total;
    const seen = prev.seen.includes(org) ? prev.seen : [...prev.seen, org];
    let done = Math.max(prev.done, count(p.done) ?? 0, seen.length);
    if (total !== null) done = Math.min(done, total);
    const failed = Math.max(prev.failed, Math.min(count(p.failed) ?? 0, done));
    return { ...prev, phase: "syncing", done, total, failed, seen, lastEventAt: at, result: null };
  }

  if (a.type === "done") {
    const orgs: OrgResult[] = [];
    const names = new Set<string>();
    for (const o of asArray<Record<string, unknown>>(p.orgs)) {
      if (!isObj(o)) continue;
      const name = orgName(o.org);
      if (names.has(name) && name !== "(unnamed org)") continue; // duplicate entry
      names.add(name);
      const ok = o.ok === true;
      orgs.push({ org: name, ok, prs: ok ? (count(o.prs) ?? 0) : 0, error: ok ? null : (errCode(o.error) ?? "Unknown") });
    }
    const runErr = errCode(p.error);
    const ok = p.ok === true && runErr === null && orgs.every((o) => o.ok);
    const hasDetail = (p.detail_prs !== undefined && p.detail_prs !== null) || (p.detail_error !== undefined && p.detail_error !== null);
    const detail = hasDetail ? { prs: count(p.detail_prs) ?? 0, error: errCode(p.detail_error) } : null;
    const sweep =
      p.sweep_ran === true
        ? { closed: count(p.sweep_closed) ?? 0, unverifiable: count(p.sweep_unverifiable) ?? 0, error: errCode(p.sweep_error) }
        : null;
    return {
      ...initialSyncRun,
      phase: "done",
      lastEventAt: at,
      result: { ok, error: runErr, finishedAt: isoMs(p.finished_at), orgs, detail, ...(sweep ? { sweep } : {}) },
      doneAt: at,
    };
  }
  return s;
}

/** Fold one Detail event into the detail progress; never goes backwards. */
function detailStep(prev: DetailProgress | null, p: Record<string, unknown>): DetailProgress {
  const d = prev ?? { done: 0, total: null, failed: 0 };
  const totalIn = count(p.total);
  const total = totalIn !== null && totalIn > 0 && totalIn <= MAX_ORGS ? totalIn : d.total;
  let done = Math.max(d.done, count(p.done) ?? 0);
  if (total !== null) done = Math.min(done, total);
  const failed = Math.max(d.failed, Math.min(count(p.failed) ?? 0, done));
  return { done, total, failed };
}

function staleMsOf(a: { staleMs?: unknown }): number {
  const v = finite(a.staleMs);
  return v !== null && v > 0 ? v : DEFAULT_STALE_MS;
}

export interface SyncRunView {
  headline: string;
  tone: "needs" | "ok" | "attn" | "wait" | "neutral";
  rows: OrgResult[];
  /** Detail-phase line, separate from the per-org headline; absent when the
   *  run has no detail phase to show, so Discovery-only runs and old
   *  payloads give exactly the view they always did. */
  detail?: string;
  /** Closure-sweep line (#57); absent unless a Sweep event arrived in this
   *  run or the done event says sweep_ran: true. */
  sweep?: string;
}

/** Display text for a run. Pure; never throws. */
export function syncRunView(s: SyncRunState, formatTime: (ms: number) => string = localHhMm): SyncRunView {
  if (!isObj(s)) return { headline: "No sync this session yet.", tone: "neutral", rows: [] };
  switch (s.phase) {
    case "syncing":
      return {
        headline: s.total !== null ? `Syncing ${s.done}/${s.total}` : "Syncing",
        tone: "needs",
        rows: [],
        ...detailLine(s.detail),
        ...sweepProgressLine(s.sweep),
      };
    case "stalled": {
      const t = safeTime(s.lastEventAt, formatTime);
      return {
        headline: t ? `No sync update since ${t}; the run may have stopped.` : "No recent sync update; the run may have stopped.",
        tone: "wait",
        rows: [],
      };
    }
    case "done": {
      const r = s.result;
      const rows = r?.orgs ?? [];
      const failed = rows.filter((o) => !o.ok).length;
      const t = safeTime(r?.finishedAt ?? s.doneAt, formatTime);
      const when = t ? ` at ${t}` : "";
      const d = isObj(r?.detail) ? (r.detail as DetailResult) : null;
      const detail = d && !d.error ? { detail: `PR details: ${d.prs} ${d.prs === 1 ? "PR" : "PRs"} updated` } : {};
      // A failed detail phase is named next to any org or run failure (#57).
      const detailFail = d?.error ? `; PR details failed (${d.error})` : "";
      const extra = { ...detail, ...sweepResultLine(r?.sweep) };
      if (r?.error) return { headline: `Sync failed${when} (${r.error})${detailFail}`, tone: "attn", rows, ...extra };
      if (failed) return { headline: `Synced${when}: ${failed} of ${rows.length} orgs failed${detailFail}`, tone: "attn", rows, ...extra };
      if (detailFail) return { headline: `Synced${when}${detailFail}`, tone: "attn", rows, ...extra };
      return { headline: `Synced${when}`, tone: "ok", rows, ...extra };
    }
    default:
      return { headline: "No sync this session yet.", tone: "neutral", rows: [] };
  }
}

function detailLine(d: DetailProgress | null): { detail?: string } {
  if (!isObj(d)) return {};
  return { detail: d.total !== null ? `PR details: batch ${d.done}/${d.total}` : "PR details: syncing" };
}

function sweepProgressLine(d: DetailProgress | null | undefined): { sweep?: string } {
  if (!isObj(d)) return {};
  return { sweep: d.total !== null ? `Closed-PR sweep: batch ${d.done}/${d.total}` : "Closed-PR sweep: running" };
}

function sweepResultLine(w: SweepResult | null | undefined): { sweep?: string } {
  if (!isObj(w)) return {};
  if (w.error) return { sweep: `Closed-PR sweep failed (${w.error})` };
  const n = (k: number) => `${k} ${k === 1 ? "PR" : "PRs"}`;
  return { sweep: `Closed-PR sweep: ${n(w.closed)} closed, ${w.unverifiable} unverifiable` };
}
