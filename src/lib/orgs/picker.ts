// Org picker view model (U7/S5). Pure; never throws.
// The enabled flag is authoritative in the database (U20): these helpers only
// shape what list_orgs / refresh_orgs returned for display and never decide
// what is syncable. Failures map to fixed words per typed code.
import type { OrgsError } from "../bindings";

export interface OrgIn {
  login?: unknown;
  enabled?: unknown;
  /** The signed-in account's own namespace rather than an organisation. */
  personal?: unknown;
}

export interface OrgRow {
  /** The login exactly as stored; what set_org_enabled is called with. */
  login: string;
  /** Plain text label (never HTML). */
  label: string;
  enabled: boolean;
  /** The signed-in account's own namespace; shown first and marked "(User scope)". */
  personal: boolean;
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
      const { login, enabled, personal } = o as OrgIn;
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
        personal: personal === true,
        toggleable: ok,
      });
    }
    rows.sort((a, b) => Number(b.personal) - Number(a.personal) || a.label.toLowerCase().localeCompare(b.label.toLowerCase()));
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
  /** Per-org results; `org` is the login from OrgSyncResult.org. */
  orgs?: unknown;
  /** The detail phase's outcome ({ error }), when the run had one. */
  detail?: unknown;
}

export type SyncStepState = "todo" | "current" | "done" | "attention";

/**
 * U7 clause 3: the first-run sync step, from the enabled org logins, the
 * live run's phase and the last FINISHED run's result (kept across a later
 * run in flight). Coverage comes first:
 * - no org enabled -> todo
 * - the live run stalled -> attention
 * - no finished run, or one that covered none of the enabled orgs (the
 *   empty-org run), -> current, whatever its run error or ok flag
 * - it covered an enabled org and: an enabled org failed, or it reported a
 *   run-level error, or ok:false that no failed org explains -> attention
 *   (a failed org that is no longer enabled is ignored)
 * - it covered every enabled org, all ok -> done
 * - otherwise (partial coverage) -> current
 * A run in flight never changes a done step; it turns any other step into
 * current until it finishes.
 * Logins compare ignoring case, as GitHub logins do.
 */
export function firstSyncStep(
  enabled: readonly unknown[] | null | undefined,
  runPhase: unknown,
  lastFinished: RunResultIn | null | undefined,
): SyncStepState {
  const on = new Set(
    (Array.isArray(enabled) ? enabled : [])
      .filter((l): l is string => typeof l === "string" && l.trim() !== "")
      .map((l) => l.toLowerCase()),
  );
  if (on.size === 0) return "todo";
  if (runPhase === "stalled") return "attention";
  const finished = finishedState(on, lastFinished);
  if (runPhase === "syncing" && finished !== "done") return "current";
  return finished;
}

function finishedState(on: Set<string>, result: RunResultIn | null | undefined): SyncStepState {
  if (typeof result !== "object" || result === null) return "current";
  const rows = (Array.isArray(result.orgs) ? (result.orgs as unknown[]) : []).filter(
    (o): o is { org?: unknown; ok?: unknown } => typeof o === "object" && o !== null,
  );
  const covered = new Map<string, boolean>();
  let anyFailed = false;
  for (const r of rows) {
    if (r.ok !== true) anyFailed = true;
    if (typeof r.org !== "string") continue;
    const key = r.org.toLowerCase();
    if (!on.has(key)) continue; // not enabled now: ignore it
    covered.set(key, (covered.get(key) ?? true) && r.ok === true);
  }
  if (covered.size === 0) return "current"; // coverage first: e.g. the empty-org run
  if ([...covered.values()].some((ok) => !ok)) return "attention";
  if (result.error !== null && result.error !== undefined) return "attention";
  if (result.ok !== true && !anyFailed) return "attention";
  return covered.size === on.size ? "done" : "current";
}

/**
 * First-run stepper (U7): gh check, org pick, first sync. Inputs are the
 * outputs of the existing status pieces (ghPanel state/title, the stored
 * enabled orgs, the live run's phase/headline and the last finished run's
 * result/headline).
 */
export function firstRunSteps(input: {
  ghState?: string | null;
  ghTitle?: string | null;
  enabledLogins?: readonly unknown[] | null;
  runPhase?: string | null;
  /** The last finished run's result (kept while a later run is in flight). */
  runResult?: RunResultIn | null;
  /** The live run's headline (Syncing n/N, stalled message, ...). */
  runHeadline?: string | null;
  /** When the last finished run ended, as hh:mm; anything else is dropped. */
  finishedTime?: string | null;
}): Step[] {
  const i = typeof input === "object" && input !== null ? input : {};
  const ghDone = i.ghState === "ok";
  const logins = Array.isArray(i.enabledLogins)
    ? i.enabledLogins.filter((l): l is string => typeof l === "string" && l.trim() !== "")
    : [];
  const n = new Set(logins.map((l) => l.toLowerCase())).size;
  const orgsDone = n > 0;
  const sync = firstSyncStep(logins, i.runPhase, i.runResult);
  const text = (v: unknown, d: string) => (typeof v === "string" && v ? v : d);
  let syncDetail: string;
  if (sync === "todo") syncDetail = "Waiting for an enabled org";
  else if (sync === "current" && i.runPhase === "syncing") syncDetail = text(i.runHeadline, "Syncing");
  else if (sync === "attention" && i.runPhase === "stalled") syncDetail = text(i.runHeadline, "Sync needs attention");
  else syncDetail = finishedText(sync, logins, i.runResult, i.finishedTime);
  return [
    { id: "gh", title: "Check the GitHub CLI", detail: text(i.ghTitle, "Not checked yet"), state: state(ghDone, true) },
    {
      id: "orgs",
      title: "Pick your orgs",
      detail: orgsDone ? `${n} ${n === 1 ? "org" : "orgs"} enabled` : "No org enabled yet",
      state: state(orgsDone, ghDone),
    },
    { id: "sync", title: "First sync", detail: syncDetail, state: sync },
  ];
}

const SAFE_CODE = /^[A-Za-z][A-Za-z0-9]{0,39}$/;

function safeCode(v: unknown): string | null {
  if (v === null || v === undefined) return null;
  return typeof v === "string" && SAFE_CODE.test(v) ? v : "Unknown";
}

/**
 * Step 3 text from the last finished run (#54), built from the same facts as
 * the step state so the two never disagree:
 * - done: "Synced at hh:mm", ignoring failed orgs that are no longer enabled;
 * - attention: says what failed and never reads "Synced", even for an
 *   ok:false run that no failed org explains;
 * - current after a failed run that covered no enabled org: says the run
 *   failed, not that it is waiting for the first sync.
 */
function finishedText(
  sync: SyncStepState,
  logins: readonly string[],
  result: RunResultIn | null | undefined,
  time: unknown,
): string {
  const t = typeof time === "string" && /^\d{2}:\d{2}$/.test(time) ? time : null;
  const at = t ? ` at ${t}` : "";
  const r = typeof result === "object" && result !== null ? result : null;
  const on = new Set(logins.map((l) => l.toLowerCase()));
  const rows = (Array.isArray(r?.orgs) ? (r.orgs as unknown[]) : []).filter(
    (o): o is { org?: unknown; ok?: unknown } => typeof o === "object" && o !== null,
  );
  const anyFailed = rows.some((o) => o.ok !== true);
  const failedEnabled = new Set(
    rows
      .filter((o) => o.ok !== true && typeof o.org === "string" && on.has(o.org.toLowerCase()))
      .map((o) => (o.org as string).toLowerCase()),
  ).size;
  const runErr = r ? safeCode(r.error) : null;
  const runFailed = r !== null && (runErr !== null || (r.ok !== true && !anyFailed));
  const det = typeof r?.detail === "object" && r.detail !== null ? safeCode((r.detail as { error?: unknown }).error) : null;
  const detailFail = det ? `; PR details failed (${det})` : "";

  if (sync === "done") return `Synced${at}${detailFail}`;
  if (sync === "attention") {
    if (runErr) return `Sync failed${at} (${runErr})${detailFail}`;
    if (failedEnabled) {
      const n = on.size;
      return `Sync${at}: ${failedEnabled} of ${n} enabled ${n === 1 ? "org" : "orgs"} failed${detailFail}`;
    }
    return `Sync failed${at}${detailFail}`;
  }
  // current, no run in flight
  if (runFailed) return `Last sync failed${at}${runErr ? ` (${runErr})` : ""}; no enabled org synced yet`;
  return "Waiting for first sync";
}

function state(done: boolean, ready: boolean): StepState {
  return done ? "done" : ready ? "current" : "todo";
}
