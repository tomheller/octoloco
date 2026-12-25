// Reviewers panel and review threads (U9 part 3, U10, U12): pure helpers
// that turn get_pr_detail's participants, reviews and threads into rows.
import type { Participant, Review, Thread } from "../../bindings";
import { isWebUrl } from "../../opener";

export type ReviewerKind = "user" | "team" | "bot";

export interface ReviewerRow {
  login: string;
  kind: ReviewerKind;
  /** The latest submitted review's state, else PENDING (draft review) or REQUESTED. */
  state: string;
  /** Asked to review (a REVIEW_REQUESTED participant). */
  requested: boolean;
  /** A person who reviewed and is not asked at the moment: can be asked again (U80). */
  canAsk: boolean;
}

const KIND_ORDER: Record<ReviewerKind, number> = { user: 0, team: 1, bot: 2 };

export const REVIEW_STATE_LABEL: Record<string, string> = {
  APPROVED: "Approved",
  CHANGES_REQUESTED: "Changes requested",
  COMMENTED: "Commented",
  DISMISSED: "Dismissed",
  PENDING: "Pending",
  REQUESTED: "Review requested",
};

export function reviewStateLabel(state: string): string {
  return REVIEW_STATE_LABEL[state] ?? state.toLowerCase().replace(/_/g, " ");
}

function isBot(login: string): boolean {
  return /\[bot\]$/i.test(login.trim());
}

/**
 * Everyone asked to review or who reviewed: one row per login (any case),
 * users first, then teams, then bots, each by login.
 */
export function reviewerRows(participants: readonly Participant[], reviews: readonly Review[]): ReviewerRow[] {
  type Acc = { login: string; team: boolean; requested: boolean; latest: Review | null; pending: boolean };
  const by = new Map<string, Acc>();
  const get = (login: string): Acc => {
    const key = login.trim().toLowerCase();
    let a = by.get(key);
    if (!a) {
      a = { login: login.trim(), team: false, requested: false, latest: null, pending: false };
      by.set(key, a);
    }
    return a;
  };
  for (const p of participants) {
    if (!p.login || p.login.trim() === "") continue;
    if (p.role !== "REVIEWER" && p.role !== "REVIEW_REQUESTED") continue;
    const a = get(p.login);
    a.team ||= p.is_team;
    a.requested ||= p.role === "REVIEW_REQUESTED";
  }
  for (const r of reviews) {
    const login = r.author_login;
    if (!login || login.trim() === "") continue;
    const a = get(login);
    if (!r.submitted_at) {
      a.pending = true;
      continue;
    }
    if (!a.latest || (a.latest.submitted_at ?? "") <= r.submitted_at) a.latest = r;
  }
  return [...by.values()]
    .map((a): ReviewerRow => ({
      login: a.login,
      kind: a.team ? "team" : isBot(a.login) ? "bot" : "user",
      state: a.latest ? a.latest.state : a.pending ? "PENDING" : "REQUESTED",
      requested: a.requested,
      canAsk: !a.team && !isBot(a.login) && !a.requested && a.latest !== null,
    }))
    .sort((x, y) => KIND_ORDER[x.kind] - KIND_ORDER[y.kind] || x.login.localeCompare(y.login));
}

/** Where a thread opens: its first comment with a web URL, else the PR's own URL. */
export function threadUrl(thread: Thread, prUrl: string | null | undefined): string | null {
  for (const c of thread.comments) if (isWebUrl(c.url)) return c.url;
  return isWebUrl(prUrl) ? prUrl : null;
}

/** "path:line", "path", or "General" for a thread without a file. */
export function threadPlace(thread: Thread): string {
  if (!thread.path) return "General";
  return thread.line != null ? `${thread.path}:${thread.line}` : thread.path;
}
