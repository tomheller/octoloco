// Org picker view model (U7/S5). Pure; never throws.
// The enabled flag is authoritative in the database (U20): these helpers only
// shape what list_orgs / refresh_orgs returned for display and never decide
// what is syncable. Failures map to fixed words per typed code.
import type { OrgsError } from "../bindings";

export interface OrgIn {
  login?: unknown;
  enabled?: unknown;
}

export interface OrgRow {
  /** The login exactly as stored; what set_org_enabled is called with. */
  login: string;
  /** Plain text label (never HTML). */
  label: string;
  enabled: boolean;
  /** False for a row whose login cannot be sent back (empty, not a string). */
  toggleable: boolean;
}

export interface OrgListView {
  rows: OrgRow[];
  enabledCount: number;
  /** Rows dropped because another login matched ignoring case. */
  duplicates: number;
}

const MESSAGES: Record<OrgsError, string> = {
  GhMissing: "The GitHub CLI isn't installed.",
  NotAuthenticated: "gh isn't signed in. Run gh auth login, then try again.",
  RateLimited: "GitHub's rate limit is used up. Try again after it resets.",
  Network: "Couldn't reach GitHub. Check your connection.",
  GraphQl: "GitHub returned an error.",
  Parse: "GitHub's reply couldn't be read.",
  Forbidden: "GitHub refused the request.",
  InvalidLogin: "GitHub returned an invalid login, so nothing was stored.",
  UnknownOrg: "That org is no longer stored. Refresh from GitHub.",
  AmbiguousOrg: "More than one stored org matches that name.",
  Database: "The local database couldn't be read or written.",
};

/** One fixed sentence per typed code; anything else is "Unknown". */
export function orgsErrorMessage(code: unknown): string {
  if (typeof code === "string" && Object.hasOwn(MESSAGES, code)) {
    return `${MESSAGES[code as OrgsError]} (${code})`;
  }
  return "Something went wrong. (Unknown)";
}

const MAX_LABEL = 100;

function label(login: string): string {
  // Plain text only: strip control characters and cap the length.
  // eslint-disable-next-line no-control-regex
  const clean = login.replace(/[\u0000-\u001f\u007f]/g, "").trim();
  if (!clean) return "(unnamed org)";
  return clean.length > MAX_LABEL ? `${clean.slice(0, MAX_LABEL)}…` : clean;
}

/** Rows for display: de-duplicated ignoring case, sorted by name. */
export function orgListView(orgs: unknown): OrgListView {
  try {
    const rows: OrgRow[] = [];
    const seen = new Set<string>();
    let duplicates = 0;
    for (const o of Array.isArray(orgs) ? (orgs as unknown[]) : []) {
      if (typeof o !== "object" || o === null) continue;
      const { login, enabled } = o as OrgIn;
      const ok = typeof login === "string" && login.trim() !== "";
      const key = ok ? (login as string).toLowerCase() : null;
      if (key !== null) {
        if (seen.has(key)) {
          duplicates++;
          continue;
        }
        seen.add(key);
      }
      rows.push({
        login: ok ? (login as string) : "",
        label: ok ? label(login as string) : "(unnamed org)",
        enabled: enabled === true,
        toggleable: ok,
      });
    }
    rows.sort((a, b) => a.label.toLowerCase().localeCompare(b.label.toLowerCase()));
    return { rows, enabledCount: rows.filter((r) => r.enabled).length, duplicates };
  } catch {
    return { rows: [], enabledCount: 0, duplicates: 0 };
  }
}

/** Whether the stored list has an enabled org; null when not known yet. */
export function anyOrgEnabled(orgs: unknown): boolean | null {
  if (!Array.isArray(orgs)) return null;
  return orgs.some((o) => typeof o === "object" && o !== null && (o as OrgIn).enabled === true);
}

/** The list with one login's flag set (optimistic UI; reverted on failure). */
export function withEnabled<T extends OrgIn>(orgs: readonly T[], login: string, enabled: boolean): T[] {
  return orgs.map((o) => (o.login === login ? { ...o, enabled } : o));
}

export type StepState = "done" | "current" | "todo" | "attention";

export interface Step {
  id: "gh" | "orgs" | "sync";
  title: string;
  detail: string;
  state: StepState;
}

/** The parts of a finished run (syncRunReducer's result) the stepper reads. */
export interface RunResultIn {
  ok?: unknown;
  error?: unknown;
  orgs?: unknown;
}

/**
 * Whether a finished run counts as the first sync: it succeeded (sync://done
 * ok, no run-level error, no failed org) and at least one org synced. The
 * backend still runs interval/focus syncs with no org enabled and reports
 * them ok with an empty org list; those do not count.
 */
export function firstSyncSucceeded(result: RunResultIn | null | undefined): boolean {
  if (typeof result !== "object" || result === null) return false;
  if (result.ok !== true || (result.error !== null && result.error !== undefined)) return false;
  const orgs = Array.isArray(result.orgs) ? (result.orgs as unknown[]) : [];
  const valid = orgs.filter((o): o is { ok?: unknown } => typeof o === "object" && o !== null);
  return valid.length > 0 && valid.every((o) => o.ok === true);
}

/**
 * First-run stepper (U7): gh check, org pick, first sync. Inputs are the
 * outputs of the existing status pieces (ghPanel state/title and the sync
 * run phase/result/headline), so nothing is re-derived here. The sync step
 * is done only after a successful run that synced an org while one is
 * enabled; a failed or stalled run needs attention.
 */
export function firstRunSteps(input: {
  ghState?: string | null;
  ghTitle?: string | null;
  enabledCount?: number | null;
  runPhase?: string | null;
  runResult?: RunResultIn | null;
  runHeadline?: string | null;
}): Step[] {
  const i = typeof input === "object" && input !== null ? input : {};
  const ghDone = i.ghState === "ok";
  const n = typeof i.enabledCount === "number" && Number.isFinite(i.enabledCount) ? Math.max(0, Math.floor(i.enabledCount)) : 0;
  const orgsDone = n > 0;
  const ran = i.runPhase === "done" || i.runPhase === "stalled";
  const syncDone = orgsDone && i.runPhase === "done" && firstSyncSucceeded(i.runResult);
  const syncAttention = orgsDone && ran && !syncDone;
  const text = (v: unknown, d: string) => (typeof v === "string" && v ? v : d);
  const state = (done: boolean, ready: boolean): StepState => (done ? "done" : ready ? "current" : "todo");
  return [
    { id: "gh", title: "Check the GitHub CLI", detail: text(i.ghTitle, "Not checked yet"), state: state(ghDone, true) },
    {
      id: "orgs",
      title: "Pick your orgs",
      detail: orgsDone ? `${n} ${n === 1 ? "org" : "orgs"} enabled` : "No org enabled yet",
      state: state(orgsDone, ghDone),
    },
    {
      id: "sync",
      title: "First sync",
      detail: orgsDone ? text(i.runHeadline, "Not started") : "Waiting for an enabled org",
      state: syncAttention ? "attention" : state(syncDone, ghDone && orgsDone),
    },
  ];
}
