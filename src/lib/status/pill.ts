// Title-bar sync pill (DESIGN.md "Status states", U3/U19).
//
// One pure function maps what the backend reported (gh status or its error
// code, sync_status rows, the latest sync events, the online flag) to exactly
// one pill. It never throws and never echoes backend text: labels are built
// only from fixed strings, clamped numbers and formatted times.
//
// Priority: DESIGN.md lists the states from calmest to most blocking
// (Synced · Syncing n/N · Offline · Rate-limited · gh not authenticated);
// the pill shows the most blocking state that applies:
//
//   gh not authenticated > Rate-limited > Offline > Sync stalled > Syncing > Synced
//
// Sync stalled (#53): a run whose done event was missed must not show
// Syncing for ever. The staleness rule lives in syncRun's reducer (its tick
// carries the injected clock and staleness period); the pill reads that
// run state and shows "Sync stalled" in place of Syncing. A later progress
// or done event moves the run out of "stalled" and the pill follows.
//
// Status unavailable (#51): if the pill logic itself fails, the pill says so
// in an attention tone. It never falls back to Synced, which would claim a
// healthy sync nobody has seen.

import type { SyncPhase } from "../bindings";

export type PillKind = "unavailable" | "unauthenticated" | "rate-limited" | "offline" | "stalled" | "syncing" | "synced";

/** Highest priority first. */
export const PILL_PRIORITY: readonly PillKind[] = [
  "unavailable",
  "unauthenticated",
  "rate-limited",
  "offline",
  "stalled",
  "syncing",
  "synced",
];

export type PillTone = "fail" | "attn" | "wait" | "needs" | "neutral";
export type PillIcon = "warn" | "key" | "gauge" | "offline" | "sync" | "cc";

export interface Pill {
  kind: PillKind;
  label: string;
  tone: PillTone;
  icon: PillIcon;
}

/** gh error codes the pill understands; anything else is ignored. */
const GH_CODES = new Set([
  "GhMissing",
  "NotAuthenticated",
  "RateLimited",
  "Network",
  "GraphQl",
  "Parse",
  "Forbidden",
  "MissingNodeId",
  "Database",
]);

export interface RateSampleIn {
  resource?: unknown;
  remaining?: unknown;
  limit?: unknown;
  reset?: unknown; // epoch seconds
}

export interface GhStatusIn {
  installed?: unknown;
  authenticated?: unknown;
  user?: unknown;
  rate_limits?: unknown;
}

/** Result of check_gh: either the status or a typed error code. */
export type GhResultIn = { ok: GhStatusIn } | { error: unknown };

export interface ScopeRowIn {
  scope?: unknown;
  last_started?: unknown;
  last_success?: unknown;
  last_error?: unknown; // { Code: "..." } | "Unknown" | null
}

export type SyncEventIn =
  | { type: "progress"; payload: { done?: unknown; total?: unknown; error?: unknown; [k: string]: unknown } }
  | { type: "done"; payload: { ok?: unknown; finished_at?: unknown; error?: unknown; [k: string]: unknown } };

/** The live run as syncRunReducer keeps it (only these fields are read). */
export interface SyncRunIn {
  phase?: unknown;
  /** Injected-clock time of the run's last sync event. */
  lastEventAt?: unknown;
}

export interface PillInput {
  gh?: GhResultIn | null;
  scopes?: readonly ScopeRowIn[] | null;
  /** Sync events in arrival order; the last one is the latest. */
  events?: readonly SyncEventIn[] | null;
  online?: boolean | null;
  /** The live sync run; a "stalled" run shows Sync stalled, not Syncing. */
  run?: SyncRunIn | null;
  /** Current time in ms since epoch. */
  now?: number;
  /** Formats an epoch-ms time as hh:mm; defaults to local time. */
  formatTime?: (ms: number) => string;
}

const TONE: Record<PillKind, PillTone> = {
  unavailable: "attn",
  unauthenticated: "fail",
  "rate-limited": "attn",
  offline: "wait",
  stalled: "wait",
  syncing: "needs",
  synced: "neutral",
};

const ICON: Record<PillKind, PillIcon> = {
  unavailable: "warn",
  unauthenticated: "key",
  "rate-limited": "gauge",
  offline: "offline",
  stalled: "sync",
  syncing: "sync",
  synced: "cc",
};

type PhaseKey = SyncPhase | "Unknown";

/** Pill text per sync phase (#57); null: no numbers for an unknown phase. */
const PHASE_LABEL: Record<PhaseKey, string | null> = {
  Discovery: "Syncing",
  Detail: "Syncing PR details",
  Sweep: "Checking closed PRs",
  Unknown: null,
};

/** A progress payload's phase: absent or null reads as Discovery (payloads
 *  written before phases existed). */
export function phaseKey(v: unknown): PhaseKey {
  if (v === undefined || v === null || v === "Discovery") return "Discovery";
  if (v === "Detail" || v === "Sweep") return v;
  return "Unknown";
}

// Larger org counts are implausible; show "Syncing" without numbers.
const MAX_SCOPES = 100_000;

// The latest time a JS Date can represent.
const MAX_DATE_MS = 8.64e15;

export function localHhMm(ms: number): string {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

export function isObj(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null;
}

export function code(v: unknown): string | null {
  if (typeof v === "string" && GH_CODES.has(v)) return v;
  if (isObj(v) && typeof v.Code === "string" && GH_CODES.has(v.Code)) return v.Code;
  return null;
}

export function finite(v: unknown): number | null {
  return typeof v === "number" && Number.isFinite(v) ? v : null;
}

function validMs(ms: number | null): number | null {
  return ms !== null && Math.abs(ms) <= MAX_DATE_MS ? ms : null;
}

export function isoMs(v: unknown): number | null {
  if (typeof v !== "string") return null;
  const ms = Date.parse(v);
  return Number.isNaN(ms) ? null : validMs(ms);
}

export function safeTime(ms: number | null, fmt: (ms: number) => string): string | null {
  if (ms === null) return null;
  try {
    const s = fmt(ms);
    return typeof s === "string" && /^\d{2}:\d{2}$/.test(s) ? s : null;
  } catch {
    return null;
  }
}

function make(kind: PillKind, label: string): Pill {
  return { kind, label, tone: TONE[kind], icon: ICON[kind] };
}

export function asArray<T>(v: unknown): T[] {
  return Array.isArray(v) ? (v as T[]) : [];
}

/** Shown when the pill logic fails: an explicit attention state, never Synced. */
export const UNAVAILABLE_PILL: Pill = Object.freeze({
  kind: "unavailable",
  label: "Sync status unavailable",
  tone: "attn",
  icon: "warn",
});

/** Maps backend state to exactly one pill. Pure; never throws. */
export function statusPill(input: PillInput | null | undefined): Pill {
  try {
    return compute(isObj(input) ? input : {});
  } catch {
    return { ...UNAVAILABLE_PILL };
  }
}

function compute(input: PillInput): Pill {
  const fmt = typeof input.formatTime === "function" ? input.formatTime : localHhMm;
  const now = finite(input.now) ?? Date.now();
  const gh = isObj(input.gh) ? input.gh : null;
  const ghOk = gh && "ok" in gh && isObj(gh.ok) ? (gh.ok as GhStatusIn) : null;
  const ghErr = gh && "error" in gh ? code(gh.error) : null;
  const scopes = asArray<ScopeRowIn>(input.scopes).filter(isObj);
  const events = asArray<SyncEventIn>(input.events).filter(
    (e) => isObj(e) && isObj(e.payload) && (e.type === "progress" || e.type === "done"),
  );
  const latest = events.length ? events[events.length - 1] : null;
  const latestDone = [...events].reverse().find((e) => e.type === "done") ?? null;

  // Current sync error codes: the latest run's error and each scope's.
  const syncCodes = new Set<string>();
  const runErr = latestDone ? code(latestDone.payload.error) : null;
  if (runErr) syncCodes.add(runErr);
  for (const s of scopes) {
    const c = code(s.last_error);
    if (c) syncCodes.add(c);
  }

  // 1. gh not authenticated. A successful gh check is authoritative.
  const unauth = ghOk
    ? ghOk.installed === false || ghOk.authenticated === false
    : ghErr === "NotAuthenticated" ||
      ghErr === "GhMissing" ||
      syncCodes.has("NotAuthenticated") ||
      syncCodes.has("GhMissing");
  if (unauth) return make("unauthenticated", "gh not authenticated");

  // 2. Rate-limited: an exhausted sample whose reset is still ahead, or a
  //    RateLimited code from gh or the sync.
  let resetMs: number | null = null;
  let exhausted = false;
  for (const r of asArray<RateSampleIn>(ghOk?.rate_limits)) {
    if (!isObj(r)) continue;
    const remaining = finite(r.remaining);
    const reset = finite(r.reset);
    const ms = reset === null ? null : validMs(reset * 1000);
    if (remaining === null || remaining > 0) continue;
    if (ms !== null && ms <= now) continue; // window already reset
    exhausted = true;
    if (ms !== null && (resetMs === null || ms > resetMs)) resetMs = ms;
  }
  if (exhausted || ghErr === "RateLimited" || syncCodes.has("RateLimited")) {
    const t = safeTime(resetMs, fmt);
    return make("rate-limited", t ? `Rate-limited (resets ${t})` : "Rate-limited");
  }

  // 3. Offline: the OS says so, or gh could not reach GitHub.
  if (input.online === false || ghErr === "Network") {
    let cached: number | null = null;
    for (const s of scopes) {
      const ms = isoMs(s.last_success);
      if (ms !== null && (cached === null || ms > cached)) cached = ms;
    }
    if (latestDone && latestDone.payload.ok === true) {
      const ms = isoMs(latestDone.payload.finished_at);
      if (ms !== null && (cached === null || ms > cached)) cached = ms;
    }
    const t = safeTime(cached, fmt);
    return make("offline", t ? `Offline (cached ${t})` : "Offline");
  }

  // 4. Sync stalled: the reducer saw no sync event for the staleness
  //    period (a missed done). Its time is the last event's, never now.
  const run = isObj(input.run) ? input.run : null;
  if (run && run.phase === "stalled") {
    const t = safeTime(validMs(finite(run.lastEventAt)), fmt);
    return make("stalled", t ? `Sync stalled (last update ${t})` : "Sync stalled");
  }

  // 5. Syncing: the latest event is a progress tick (no done after it).
  //    Discovery counts orgs; Detail and Sweep count batches across orgs
  //    (#57), so each gets its own label and never reads as an org count.
  //    An unrecognised phase shows plain "Syncing" without numbers.
  if (latest && latest.type === "progress") {
    const prefix = PHASE_LABEL[phaseKey(latest.payload.phase)];
    if (prefix === null) return make("syncing", "Syncing");
    const totalRaw = finite(latest.payload.total);
    const total = totalRaw === null ? null : Math.floor(totalRaw);
    if (total === null || total <= 0 || total > MAX_SCOPES) return make("syncing", prefix);
    const doneRaw = finite(latest.payload.done) ?? 0;
    const done = Math.min(Math.max(Math.floor(doneRaw), 0), total);
    return make("syncing", `${prefix} ${done}/${total}`);
  }

  // 6. Synced.
  return make("synced", "Synced");
}
