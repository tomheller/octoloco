// Dev-only harness (pnpm dev:mock): the real App on mock data, no Tauri.
// Query: ?dark=1 forces dark, ?zero=1 shows inbox zero, ?multi=1 adds a second account, ?update=1 finds a newer version.
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "../app.css";
import { applyAccent, loadAccent } from "../lib/accent";
import { mount } from "svelte";
import App from "../App.svelte";
import { mockApi } from "../lib/shell/mockApi";
import { inboxRow, prDetail, prSummary } from "../lib/inbox/fixtures";
const q = new URLSearchParams(location.search);
localStorage.setItem("octoloco.firstRunDone", "1");
if (q.get("dark")) localStorage.setItem("octoloco.theme", "dark"); else localStorage.removeItem("octoloco.theme");
const api: any = mockApi();
const multi = q.get("multi");
const ago = (h: number) => new Date(Date.now() - h * 3600_000).toISOString();
const R = (n: number, reason: string, bucket: string, title: string, repo: string, author: string, hours: number, over: any = {}) =>
  inboxRow({ node_id: "PR_" + n, number: n, title, reason, bucket, repo_full_name: repo, author_login: author, remote_updated_at: ago(hours), ...over });
const needs = [
  R(412, "REVIEW_REQUESTED", "NEEDS_ME", "Add usage-based billing page", "acme/web", "priya-r", 3, { ci_state: "SUCCESS", additions: 412, deletions: 38 }),
  R(87, "RE_REVIEW_REQUESTED", "NEEDS_ME", "Retry webhook deliveries with backoff", "acme/api", "marcus-b", 5, { ci_state: "PENDING", additions: 120, deletions: 40 }),
  R(1290, "NEW_COMMITS_SINCE_MY_REVIEW", "NEEDS_ME", "Migrate session store to Redis streams", "acme/api", "jlindqvist", 9, { additions: 260, deletions: 175 }),
  R(31, "MENTIONED", "NEEDS_ME", "Bump tokio from 1.51 to 1.54", "lumen/sdk", "dependabot[bot]", 26, { additions: 4, deletions: 4 }),
  R(655, "CHANGES_REQUESTED", "NEEDS_ME", "Rework the onboarding checklist", "acme/web", "tomheller", 30, { review_decision: "CHANGES_REQUESTED", additions: 88, deletions: 61 }),
  R(640, "CI_FAILING", "NEEDS_ME", "Cache the org chart query", "acme/api", "tomheller", 52, { ci_state: "FAILURE", additions: 33, deletions: 9 }),
  R(44, "MERGE_CONFLICT", "NEEDS_ME", "Document the release process", "lumen/docs", "tomheller", 96, { additions: 120, deletions: 2 }),
  R(639, "READY_TO_MERGE", "NEEDS_ME", "Fix off-by-one in pagination", "acme/api", "tomheller", 120, { review_decision: "APPROVED", additions: 6, deletions: 6 }),
];
const wait = [R(201, "AWAITING_REVIEWERS", "WAITING", "Split the invoice export job", "acme/api", "tomheller", 20), R(202, "DRAFT", "WAITING", "Spike: offline mode for the editor", "acme/web", "tomheller", 70, { is_draft: true })];
api.inbox = { rows: { NeedsMe: q.get("zero") ? [] : needs, Pinned: [], Waiting: wait, Done: [R(301, "REVIEW_REQUESTED", "NEEDS_ME", "Add dark mode toggle", "acme/web", "priya-r", 200)] },
  tally: { needs_me: q.get("zero") ? 0 : needs.length, pinned: 0, waiting: 2, done: 1 } };
const RP = (id: number, org: string, name: string, over: any = {}) => ({ repo_id: id, org, name, full_name: `${org}/${name}`, default_branch: "main", is_archived: false, local_path: null, clone_target: `/home/tom/code/${org}/${name}`, open_prs: 0, ...over });
api.repos = [RP(1, "acme", "api", { local_path: "/home/tom/code/acme/api", open_prs: 5 }), RP(2, "acme", "web", { open_prs: 2 }), RP(3, "acme", "infra"), RP(4, "acme", "legacy-billing", { is_archived: true }), RP(5, "lumen", "docs"), RP(6, "lumen", "sdk", { local_path: "/home/tom/code/lumen/sdk" })];
api.accounts = multi ? [
  { login: "tomheller", active: true, enabled: false, signed_in: true, orgs: ["acme", "lumen"] },
  { login: "tom-work", active: false, enabled: true, signed_in: true, orgs: ["corp"] },
] : [{ login: "tomheller", active: true, enabled: false, signed_in: true, orgs: ["acme", "lumen"] }];
const when = (h: number) => ago(h);
api.getPrDetailImpl = async (id: string) => ({ ok: prDetail({
  summary: prSummary({
    node_id: id, repo_full_name: "acme/web", number: 412, title: "Add usage-based billing page", author_login: "priya-r", head_ref: "priya/billing-usage", base_ref: "main",
    url: "https://github.com/acme/web/pull/412", labels: ["billing", "frontend"], review_decision: null, ci_state: "SUCCESS", created_at: when(30), remote_updated_at: when(3),
    body: "Adds the usage page under Settings > Billing.\n\n- Monthly usage chart with a per-project breakdown\n- CSV export of the current period\n- Empty state for accounts without usage yet",
    participants: [],
  }),
  reviews: [{ id: "r1", author_login: "marcus-b", state: "COMMENTED", commit_sha: null, submitted_at: when(8) }],
  check_runs: [
    { id: "c1", head_sha: "c".repeat(40), name: "build", status: "COMPLETED", conclusion: "SUCCESS", is_required: true, details_url: null, completed_at: when(3) },
    { id: "c2", head_sha: "c".repeat(40), name: "test (unit)", status: "COMPLETED", conclusion: "SUCCESS", is_required: true, details_url: null, completed_at: when(3) },
    { id: "c3", head_sha: "c".repeat(40), name: "lint", status: "COMPLETED", conclusion: "SUCCESS", is_required: false, details_url: null, completed_at: when(3) },
  ],
  files: [
    { path: "src/routes/billing/Usage.svelte", additions: 214, deletions: 0, status: "added" },
    { path: "src/lib/billing/usage.ts", additions: 96, deletions: 4, status: "modified" },
    { path: "src/lib/billing/csv.ts", additions: 52, deletions: 0, status: "added" },
    { path: "src/routes/billing/Plans.svelte", additions: 50, deletions: 34, status: "modified" },
  ],
  files_total: 4,
}) });
// ?update=1: a newer version waits on the next check (Settings > About, "Check for updates").
const updates = {
  check: async () => ({ ok: q.get("update") ? { version: "0.3.0", current: "0.2.0", notes: "## v0.3.0\n- Features" } : null }),
  install: async () => { await new Promise((r) => setTimeout(r, 1200)); return { ok: null as null }; },
  restart: async () => {},
  getChecks: async () => true,
  setChecks: async () => ({ ok: null as null }),
  version: async () => "0.2.0",
};
applyAccent(loadAccent());
mount(App, { target: document.getElementById("app")!, props: { api, updates } });
