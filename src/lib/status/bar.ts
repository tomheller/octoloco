// Status bar facts (U3): last synced, API rate limit and current errors.
// Pure; never throws; errors are typed codes only, never backend text.
import {
  asArray,
  code,
  finite,
  isObj,
  isoMs,
  localHhMm,
  safeTime,
  type PillInput,
  type RateSampleIn,
  type ScopeRowIn,
} from "./pill";

export interface StatusBarFacts {
  /** hh:mm of the latest successful sync, or null if none is known. */
  lastSynced: string | null;
  /** The tightest rate-limit bucket, or null if gh gave none. */
  rate: { remaining: number; limit: number } | null;
  /** Distinct typed error codes from scopes and the latest run. */
  errors: string[];
}

export function statusBar(input: PillInput | null | undefined): StatusBarFacts {
  try {
    return compute(isObj(input) ? input : {});
  } catch {
    return { lastSynced: null, rate: null, errors: [] };
  }
}

function compute(input: PillInput): StatusBarFacts {
  const fmt = typeof input.formatTime === "function" ? input.formatTime : localHhMm;
  const scopes = asArray<ScopeRowIn>(input.scopes).filter(isObj);

  let last: number | null = null;
  const errors = new Set<string>();
  for (const s of scopes) {
    const ms = isoMs(s.last_success);
    if (ms !== null && (last === null || ms > last)) last = ms;
    const c = code(s.last_error);
    if (c) errors.add(c);
    else if (s.last_error === "Unknown") errors.add("Unknown");
  }
  const events = asArray<{ type?: unknown; payload?: Record<string, unknown> }>(input.events);
  const done = [...events].reverse().find((e) => isObj(e) && e.type === "done" && isObj(e.payload));
  if (done?.payload) {
    const c = code(done.payload.error);
    if (c) errors.add(c);
    if (done.payload.ok === true) {
      const ms = isoMs(done.payload.finished_at);
      if (ms !== null && (last === null || ms > last)) last = ms;
    }
  }

  let rate: StatusBarFacts["rate"] = null;
  const gh = isObj(input.gh) && "ok" in input.gh && isObj(input.gh.ok) ? input.gh.ok : null;
  for (const r of asArray<RateSampleIn>(gh?.rate_limits)) {
    if (!isObj(r)) continue;
    const remaining = finite(r.remaining);
    const limit = finite(r.limit);
    if (remaining === null || limit === null || limit < 1) continue;
    const lim = Math.floor(limit);
    const rem = Math.min(lim, Math.max(0, Math.floor(remaining)));
    if (rate === null || rem / lim < rate.remaining / rate.limit) {
      rate = { remaining: rem, limit: lim };
    }
  }

  return { lastSynced: safeTime(last, fmt), rate, errors: [...errors].sort() };
}
