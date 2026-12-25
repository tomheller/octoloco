// U1 (#71): the one place web tests build an inbox row.
//
// Every test that needs an `InboxRow_Serialize` calls `inboxRow` (or a thin
// wrapper over it) instead of writing the object literal itself, so when the
// Rust side adds a row field only this file changes.
//
// The base row is held in a variable on purpose: a variable is not a fresh
// object literal, so TypeScript runs no excess-property check against it. That
// lets the base carry the enriched fields (repo_full_name, ci_state,
// review_decision, additions, deletions) both before the bindings declare them
// and after they become required.
import type { InboxRow_Serialize, PrDetailView_Serialize, PrSummary_Serialize } from "../bindings";

const BASE_ROW = {
  node_id: "PR_1",
  repo_id: 1,
  number: 1,
  title: "PR 1",
  url: "https://github.com/acme/app/pull/1",
  author_login: "octo" as string | null,
  is_draft: false,
  my_role: "REVIEWER",
  bucket: "NEEDS_ME",
  reason: "REVIEW_REQUESTED",
  urgency: 0,
  is_stale: false,
  pinned: false,
  disposition: "ACTIVE",
  remote_updated_at: "2026-11-18T10:00:00Z",
  visible: true,
  repo_full_name: "acme/app",
  ci_state: "SUCCESS" as string | null,
  review_decision: null as string | null,
  additions: 10 as number | null,
  deletions: 2 as number | null,
  head_sha: null as string | null,
  last_viewed_sha: null as string | null,
};

/** The enriched fields every fixture row carries (see #67). */
export const ENRICHED_ROW_FIELDS = [
  "repo_full_name",
  "ci_state",
  "review_decision",
  "additions",
  "deletions",
] as const;

/** A complete inbox row; `over` replaces any field. */
export function inboxRow(over: Partial<InboxRow_Serialize> = {}): InboxRow_Serialize {
  const row = { ...BASE_ROW, ...over };
  return row;
}

/** A stored PR summary for the detail pane (#117); `over` replaces any field. */
export function prSummary(over: Partial<PrSummary_Serialize> = {}): PrSummary_Serialize {
  return {
    node_id: "PR_D",
    repo_full_name: "acme/api",
    number: 42,
    title: "Stored title from detail",
    body: "Fixes the login loop.\nSecond line.",
    url: "https://github.com/acme/api/pull/42",
    author_login: "carol",
    state: "OPEN",
    is_draft: false,
    head_ref: "fix/login",
    head_sha: "c".repeat(40),
    base_ref: "main",
    is_fork: false,
    own: false,
    staged: 0,
    review_decision: null,
    mergeable: null,
    ci_state: null,
    created_at: "2026-11-18T08:00:00Z",
    remote_updated_at: "2026-11-19T08:00:00Z",
    labels: ["bug", "security"],
    participants: [],
    ...over,
  };
}

/**
 * The changed-files fields of a detail answer (U9): no files, total unknown,
 * not truncated. Built by a function, not written in prDetail's literal,
 * so the spread below typechecks both before the bindings declare these
 * fields and after they become required; each call gets its own list.
 */
export function detailFilesDefaults() {
  return { files: [] as never[], files_total: null, files_truncated: false, reasons: [] as string[] };
}

/** A get_pr_detail answer with empty detail lists; `over` replaces any field. */
export function prDetail(over: Partial<PrDetailView_Serialize> = {}): PrDetailView_Serialize {
  return {
    summary: prSummary(),
    reviews: [],
    threads: [],
    threads_total: null,
    talk: { said: [], more: false },
    comments: [],
    check_runs: [],
    events: [],
    ...detailFilesDefaults(),
    ...over,
  };
}
