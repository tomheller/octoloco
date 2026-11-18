// Status screen gh panel (U17/U19): a view model from the check_gh result.
// Pure; never throws; failures show typed codes only, never backend text.
// read:org comes from the backend's has_read_org (K5 is decided in Rust).
import { asArray, code, finite, isObj, localHhMm, safeTime, type GhResultIn } from "./pill";

export type GhPhase = "idle" | "loading" | "done";

export type GhPanelState =
  | "no-data"
  | "loading"
  | "failed"
  | "missing"
  | "unauthenticated"
  | "missing-scope"
  | "ok";

export interface RateRow {
  resource: string;
  limit: number;
  remaining: number;
  used: number;
  resets: string | null;
  exhausted: boolean;
}

export interface GhPanel {
  state: GhPanelState;
  title: string;
  detail: string;
  /** Typed failure code when state is "failed". */
  failure: string | null;
  installed: boolean | null;
  authenticated: boolean | null;
  user: string | null;
  scopes: string[];
  missingScopes: string[];
  limits: RateRow[];
}

export interface GhPanelInput {
  phase?: GhPhase | null;
  result?: GhResultIn | null;
  formatTime?: (ms: number) => string;
}

/** K5: required gh scopes. */
export const REQUIRED_SCOPES = ["repo", "read:org"] as const;

const LOGIN = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;
const SCOPE = /^[a-z][a-z0-9_:-]{0,40}$/;
const RESOURCE = /^[a-z][a-z0-9_]{0,40}$/;
const MAX_LIMIT = 1e9;

function base(state: GhPanelState, title: string, detail: string): GhPanel {
  return {
    state,
    title,
    detail,
    failure: null,
    installed: null,
    authenticated: null,
    user: null,
    scopes: [],
    missingScopes: [],
    limits: [],
  };
}

export function ghPanel(input: GhPanelInput | null | undefined): GhPanel {
  try {
    return compute(isObj(input) ? input : {});
  } catch {
    return base("no-data", "No gh data yet", "gh has not been checked yet.");
  }
}

function rateRows(v: unknown, fmt: (ms: number) => string): RateRow[] {
  const rows: RateRow[] = [];
  for (const r of asArray<Record<string, unknown>>(v)) {
    if (!isObj(r)) continue;
    const limitRaw = finite(r.limit);
    const remRaw = finite(r.remaining);
    if (limitRaw === null || remRaw === null || limitRaw < 1 || limitRaw > MAX_LIMIT) continue;
    const limit = Math.floor(limitRaw);
    const remaining = Math.min(limit, Math.max(0, Math.floor(remRaw)));
    const reset = finite(r.reset);
    const resource = typeof r.resource === "string" && RESOURCE.test(r.resource) ? r.resource : "other";
    rows.push({
      resource,
      limit,
      remaining,
      used: limit - remaining,
      resets: safeTime(reset === null ? null : reset * 1000, fmt),
      exhausted: remaining === 0,
    });
  }
  return rows;
}

function compute(input: GhPanelInput): GhPanel {
  const fmt = typeof input.formatTime === "function" ? input.formatTime : localHhMm;
  const result = isObj(input.result) ? input.result : null;

  if (!result) {
    if (input.phase === "loading") return base("loading", "Checking gh…", "Asking the GitHub CLI for its status.");
    return base("no-data", "No gh data yet", "gh has not been checked yet.");
  }

  if ("ok" in result && isObj(result.ok)) {
    const s = result.ok as Record<string, unknown>;
    const p = base("ok", "", "");
    p.installed = s.installed === true;
    p.authenticated = s.authenticated === true;
    p.user = typeof s.user === "string" && LOGIN.test(s.user) ? s.user : null;
    p.scopes = asArray<unknown>(s.scopes).filter((x): x is string => typeof x === "string" && SCOPE.test(x));
    p.limits = rateRows(s.rate_limits, fmt);
    if (!p.installed) return { ...p, state: "missing", title: "gh is not installed", detail: "Install the GitHub CLI, then re-check." };
    if (!p.authenticated) {
      return { ...p, state: "unauthenticated", title: "gh is not signed in", detail: "Run gh auth login, then re-check." };
    }
    const missing: string[] = [];
    if (!p.scopes.includes("repo")) missing.push("repo");
    if (s.has_read_org !== true) missing.push("read:org");
    p.missingScopes = missing;
    if (missing.length) {
      return {
        ...p,
        state: "missing-scope",
        title: `Missing scope: ${missing.join(", ")}`,
        detail: `Run gh auth refresh -s ${missing.join(",")}, then re-check.`,
      };
    }
    return { ...p, title: p.user ? `Authenticated as ${p.user}` : "Authenticated", detail: "gh has the repo and read:org scopes." };
  }

  const c = "error" in result ? code(result.error) : null;
  if (c === "GhMissing") return base("missing", "gh is not installed", "Install the GitHub CLI, then re-check.");
  if (c === "NotAuthenticated") return base("unauthenticated", "gh is not signed in", "Run gh auth login, then re-check.");
  const failed = base("failed", "Couldn't check gh", "The cached inbox is still usable. Try again.");
  failed.failure = c ?? "Unknown";
  return failed;
}
