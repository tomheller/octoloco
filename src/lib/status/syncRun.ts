// Live sync run (S9/U19): a pure reducer over sync://progress and
// sync://done events plus clock ticks. Time comes in on each action (an
// injected clock), so a missed done event cannot leave "Syncing" stuck:
// after `staleMs` without an event the run is marked stalled.
//
// Robust to: duplicate progress (idempotent per org), out-of-order progress
// (the count never goes backwards), a straggling progress after done (ignored
// for orgs the done already reported), n > N, NaN, unknown error codes.
import { asArray, code, finite, isObj, localHhMm, safeTime } from "./pill";

export const DEFAULT_STALE_MS = 5 * 60_000;
/** A progress for an org the last done reported, this soon after it, is a straggler. */
export const STRAGGLER_MS = 5_000;

const LOGIN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;
const MAX_ORGS = 100_000;

export interface OrgResult {
  org: string;
  ok: boolean;
  prs: number;
  /** Typed code, "Unknown" for an unrecognised one, null when ok. */
  error: string | null;
}

export interface SyncRunState {
  phase: "idle" | "syncing" | "done" | "stalled";
  done: number;
  total: number | null;
  failed: number;
  /** Orgs seen in this run's progress events. */
  seen: string[];
  lastEventAt: number | null;
  startedAt: number | null;
  /** Set when phase is "done". */
  result: { ok: boolean; error: string | null; finishedAt: number | null; orgs: OrgResult[] } | null;
  /** When the last done arrived (for straggler detection). */
  doneAt: number | null;
  doneOrgs: string[];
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
  lastEventAt: null,
  startedAt: null,
  result: null,
  doneAt: null,
  doneOrgs: [],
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
    const org = orgName(p.org);
    const straggler = s.doneAt !== null && at - s.doneAt < STRAGGLER_MS && s.doneOrgs.includes(org);
    if (straggler) return s;
    const fresh = s.phase !== "syncing" && s.phase !== "stalled";
    const prev = fresh ? { ...initialSyncRun, startedAt: at, doneAt: s.doneAt, doneOrgs: s.doneOrgs } : s;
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
    return {
      ...initialSyncRun,
      phase: "done",
      lastEventAt: at,
      result: { ok, error: runErr, finishedAt: isoMs(p.finished_at), orgs },
      doneAt: at,
      doneOrgs: [...names],
    };
  }
  return s;
}

function staleMsOf(a: { staleMs?: unknown }): number {
  const v = finite(a.staleMs);
  return v !== null && v > 0 ? v : DEFAULT_STALE_MS;
}

export interface SyncRunView {
  headline: string;
  tone: "needs" | "ok" | "attn" | "wait" | "neutral";
  rows: OrgResult[];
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
      if (r?.error) return { headline: `Sync failed${when} (${r.error})`, tone: "attn", rows };
      if (failed) return { headline: `Synced${when}: ${failed} of ${rows.length} orgs failed`, tone: "attn", rows };
      return { headline: `Synced${when}`, tone: "ok", rows };
    }
    default:
      return { headline: "No sync this session yet.", tone: "neutral", rows: [] };
  }
}
