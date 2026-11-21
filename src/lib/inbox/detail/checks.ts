// Checks section (U9 part 4, U12 for checks): pure helpers that sort
// get_pr_detail's check runs into failing, pending and passing groups.
import type { CheckRun } from "../../bindings";
import { isWebUrl } from "../../opener";

export type CheckGroup = "failing" | "pending" | "passing";

export const GROUP_ORDER: readonly CheckGroup[] = ["failing", "pending", "passing"];
export const GROUP_LABEL: Record<CheckGroup, string> = {
  failing: "Failing",
  pending: "Pending",
  passing: "Passing",
};

const FAILING = new Set(["FAILURE", "TIMED_OUT", "CANCELLED", "ACTION_REQUIRED", "STARTUP_FAILURE", "ERROR", "STALE"]);

/** Which group a run belongs to: a failing conclusion, still running, or done otherwise. */
export function checkGroup(run: CheckRun): CheckGroup {
  const conclusion = (run.conclusion ?? "").trim().toUpperCase();
  if (FAILING.has(conclusion)) return "failing";
  const status = (run.status ?? "").trim().toUpperCase();
  if (conclusion === "" || (status !== "" && status !== "COMPLETED")) return "pending";
  return "passing";
}

/** "IN_PROGRESS" -> "In progress"; a missing value reads as an em dash. */
export function checkWord(value: string | null | undefined): string {
  const v = (value ?? "").trim();
  if (v === "") return "—";
  const words = v.toLowerCase().replace(/_/g, " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/**
 * The runs to show: those on the PR's head commit when any are stored,
 * otherwise every stored run. Grouped failing, pending, passing; by name
 * within a group.
 */
export function checkGroups(
  runs: readonly CheckRun[],
  headSha: string | null | undefined,
): { group: CheckGroup; runs: CheckRun[] }[] {
  const onHead = headSha ? runs.filter((r) => r.head_sha === headSha) : [];
  const shown = onHead.length ? onHead : [...runs];
  return GROUP_ORDER.map((group) => ({
    group,
    runs: shown
      .filter((r) => checkGroup(r) === group)
      .sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id)),
  })).filter((g) => g.runs.length > 0);
}

/** Where a check opens: its details page, else the PR's Checks tab. */
export function checkUrl(run: CheckRun, prUrl: string | null | undefined): string | null {
  if (isWebUrl(run.details_url)) return run.details_url;
  return isWebUrl(prUrl) ? `${prUrl.replace(/\/+$/, "")}/checks` : null;
}
