// Dev-only harness (pnpm dev:mock): the real App on mock data, no Tauri.
// Query: ?stress=1 loads chaos data (very long names, long lists) for layout stress tests. ?dark=1 forces dark, ?zero=1 shows inbox zero, ?multi=1 adds a second account, ?update=1 finds a newer version, ?empty=1 has orgs on but no data yet, ?empty=orgs has no org on.
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "../app.css";
import { applyAccent, loadAccent } from "../lib/accent";
import { mount } from "svelte";
import App from "../App.svelte";
import { installLinkGuard } from "../lib/linkGuard";
import { mockApi } from "../lib/shell/mockApi";
import { inboxRow, prDetail, prSummary } from "../lib/inbox/fixtures";
const q = new URLSearchParams(location.search);
localStorage.setItem("octoloco.firstRunDone", "1");
if (q.get("dark")) localStorage.setItem("octoloco.theme", "dark"); else localStorage.removeItem("octoloco.theme");
const api: any = mockApi();
const multi = q.get("multi");
const ago = (h: number) => new Date(Date.now() - h * 3600_000).toISOString().replace(/\.\d+Z$/, "Z");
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
api.inbox = { rows: { NeedsMe: q.get("zero") ? [] : needs, Pinned: [], Waiting: wait, Snoozed: [{ ...R(188, "REVIEW_REQUESTED", "NEEDS_ME", "Upgrade the build image", "acme/api", "marcus-b", 90), disposition: "SNOOZED", visible: false }], Done: [R(301, "REVIEW_REQUESTED", "NEEDS_ME", "Add dark mode toggle", "acme/web", "priya-r", 200)] },
  tally: { needs_me: q.get("zero") ? 0 : needs.length, pinned: 0, waiting: 2, done: 1, snoozed: 1 } };
// Dev-only stand-in for the Rust planner: review work, 3 + lines/40 minutes, greedy within 85%.
api.planReviewSessionImpl = async (budget: number) => {
  const work = needs.filter((r) => ["REVIEW_REQUESTED", "RE_REVIEW_REQUESTED", "NEW_COMMITS_SINCE_MY_REVIEW", "READY_TO_MERGE"].includes(r.reason));
  const est = (r: any) => Math.round((3 + ((r.additions ?? 0) + (r.deletions ?? 0)) / 40) * (r.reason === "READY_TO_MERGE" ? 0.3 : r.reason === "REVIEW_REQUESTED" ? 1 : 0.4) * 2) / 2;
  const mk = (r: any) => ({ pr_id: r.node_id, repo_full_name: r.repo_full_name, number: r.number, title: r.title, reason: r.reason, est_min: est(r), base_min: est(r), value: 100 });
  let used = 0; const items: any[] = []; const left_out: any[] = [];
  for (const r of work) { const e = est(r) + 1; if (used + e <= budget * 0.85) { used += e; items.push({ ...mk(r), why: [`about ${est(r)} min for ~${(r.additions ?? 0) + (r.deletions ?? 0)} lines`, "you were asked by name"] }); } else left_out.push({ ...mk(r), cause: e > budget ? "TooBig" : "NoRoom" }); }
  return { ok: { budget_min: budget, speed: 1, planned_min: used, items, left_out } };
};
// Dev-only review data (U58 to U61): blobs are made here, diffs by trimming common ends of a few edits.
const chart = (v2: boolean) => {
  const c = document.createElement("canvas"); c.width = 640; c.height = v2 ? 400 : 360;
  const g = c.getContext("2d")!;
  g.fillStyle = "#fff"; g.fillRect(0, 0, c.width, c.height);
  g.fillStyle = "#222"; g.font = "600 24px sans-serif"; g.fillText(v2 ? "Usage this month" : "Usage", 24, 44);
  [120, 200, 90, 240, 160].forEach((h, i) => { g.fillStyle = v2 && i === 3 ? "#e5484d" : "#5b5bd6"; const x = 40 + i * 116, y = v2 && i === 1 ? h + 30 : h; g.fillRect(x, 330 - y, 72, y); });
  return c.toDataURL();
};
const svg = (r: number) => `<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">\n  <circle cx="24" cy="24" r="${r}" fill="#5b5bd6"/>\n  <path d="M16 24l6 6 12-12" stroke="#fff" stroke-width="4" fill="none"/>\n</svg>\n`;
const big = Array.from({ length: 60 }, (_, i) => `  { id: ${i}, name: "Plan ${i}", price: ${i * 10} },`);
const page1 = `import { fetchUsage } from "../api";\n\n/** The billing page: what was used and what it costs. */\nexport async function render(el: HTMLElement) {\n  const usage = await fetchUsage();\n  const total = usage.reduce((sum, u) => sum + u.amount, 0);\n  el.innerHTML = "";\n  el.append(heading("Billing"));\n  for (const u of usage) {\n    el.append(row(u.name, u.amount));\n  }\n}\n\nexport const plans = [\n${big.join("\n")}\n];\n`;
const page2 = page1.replace("u.amount, 0)", "u.amount * u.rate, 0)").replace('  el.innerHTML = "";\n', "  el.replaceChildren();\n").replace("row(u.name, u.amount)", "row(u.name, format(u.amount * u.rate))").replace('name: "Plan 40", price: 400', 'name: "Plan 40", price: 440').replace("  }\n}\n", "  }\n  // The total goes last, after every row.\n  el.append(row(\"Total\", format(total)));\n}\n");
const blobs: Record<string, string> = { p1: page1, p2: page2, s1: svg(20), s2: svg(23), n2: "export const format = (n: number) =>\n\tnew Intl.NumberFormat(\"en\", { style: \"currency\", currency: \"EUR\" }).format(n);\n", o1: "<p>old</p>\n<b>&amp;</b>\n" };
const RF = (path: string, old_blob: string | null, new_blob: string | null, additions: number, deletions: number, over: any = {}) => ({ path, old_path: null, status: old_blob ? (new_blob ? "modified" : "removed") : "added", additions, deletions, old_blob, new_blob, binary: false, image: /png|svg/.test(path), submodule: false, viewed: false, kind: /^docs/.test(path) ? "docs" : "core", rank: /billing/.test(path) ? 100 - additions : 200 + path.length, ...over });
const reviewFiles = () => [RF("docs/usage.png", "c1", "c2", 0, 0, { binary: true }), RF("public/icons/check.svg", "s1", "s2", 1, 1), RF("public/new-logo.png", null, "c2", 0, 0, { binary: true }), RF("src/billing/format.ts", null, "n2", 2, 0), RF("src/billing/page.ts", "p1", "p2", 7, 4), RF("src/old/legacy.html", "o1", null, 0, 2), RF("pnpm-lock.yaml", "x", "x", 0, 0, { kind: "generated", rank: 999 }), RF("src/billing/rates.ts", "x", "x", 0, 0, { status: "renamed", old_path: "src/rates.ts" })];
const why = "<!-- Say what changes and why. -->\n## Why\nCustomers ask support what they will be charged. This puts it under **Settings > Billing**, with the same numbers as the invoice.\n\n## What changes\n- Monthly usage chart with a per-project breakdown\n- CSV export of the current period, see [the format](https://example.com/csv)\n- Totals use `u.rate`, so they match the invoice\n\n- [x] Works without any usage\n- [ ] Translations\n\n| Plan | Before | After |\n|---|---|---|\n| Team | 400 | 440 |\n\n```sh\npnpm dev --filter billing\n```";
const talk = { more: false, said: [
  { id: "ic1", author_login: "priya-r", body: "Ready for a look. The rates come from #411, so please **review that first**.", cut: false, at: ago(28), review: null, url: "https://github.com/acme/web/pull/412", fresh: false },
  { id: "ic2", author_login: "coverage[bot]", body: "## Coverage\n\n" + "| File | Lines | Covered |\n|---|---|---|\n" + Array.from({ length: 24 }, (_, i) => `| src/billing/part-${i}.ts | ${40 + i} | ${70 + i}% |`).join("\n"), cut: false, at: ago(27), review: null, url: null, fresh: false },
  { id: "r1", author_login: "marcus-b", body: "Nice and small. Two questions on the lines.", cut: false, at: ago(26), review: "COMMENTED", url: null, fresh: false },
  { id: "r2", author_login: "jlindqvist", body: "The total has to be right before this goes out:\n\n1. Old rows have no rate\n2. Rounding differs from the invoice\n\n> with the same numbers as the invoice\n\nThis is not the case for `EUR` yet.", cut: false, at: ago(8), review: "CHANGES_REQUESTED", url: null, fresh: true },
] };
api.openReviewImpl = async (id: string) => id === "PR_31" ? { error: "NotCloned" } : { ok: { head: "a".repeat(40), files: reviewFiles(), since: id === "PR_1290" ? { at: ago(30), on_github: true, files: reviewFiles().slice(3, 5), exact: false } : null, mark: null, offline: id === "PR_87", merged: false, own: id === "PR_655", more_threads: false, body: id === "PR_1290" ? null : why, talk: structuredClone(talk), summary: "", drafts: id === "PR_412" ? [{ id: 1, path: "src/billing/page.ts", anchor: { Lines: { start: { old: false, line: 6 }, end: { old: false, line: 6 } } }, body: "Is u.rate always set? Old rows have none.\n\n```suggestion\n  const total = usage.reduce((sum, u) => sum + u.amount * (u.rate ?? 1), 0);\n```", placed: true }, { id: 2, path: "docs/usage.png", anchor: { Area: { old: false, x: 380, y: 80, width: 90, height: 255, image_width: 640, image_height: 400 } }, body: "Why is this bar red now?", placed: true }, { id: 3, path: "src/billing/format.ts", anchor: { Lines: { start: { old: false, line: 1 }, end: { old: false, line: 2 } } }, body: "Take the currency from the account.", placed: false }, { id: 4, path: "src/billing/page.ts", anchor: { Lines: { start: { old: false, line: 5 }, end: { old: false, line: 5 } } }, body: "This throws when the request fails, and the page stays empty. Show the error.", placed: true, reply_to: null, private: false, staged_by: "Helper" }, { id: 5, path: "src/billing/format.ts", anchor: "File", body: "The design system has a `formatMoney` already.", placed: true, reply_to: null, private: false, staged_by: "Helper" }] : [], threads: id === "PR_412" ? [{ id: "T1", path: "src/billing/page.ts", anchor: { Lines: { start: { old: false, line: 8 }, end: { old: false, line: 12 } } }, resolved: false, outdated: false, notes: [{ author: "marcus-b", body: "Could this be one append call with all the rows?", at: ago(5), url: "https://github.com/acme/web/pull/412#discussion_r1" }, { author: "priya-r", body: "Yes, I will change it.", at: ago(4), url: null }] }, { id: "T2", path: "src/billing/page.ts", anchor: "File", resolved: true, outdated: true, notes: [{ author: "renovate[bot]", body: "This file is not formatted.", at: ago(50), url: null }] }] : [] } };
api.assistant.enabled = true;
api.commentHunksImpl = async () => ({ ok: [{ old_start: 0, old_count: 17, new_start: 0, new_count: 20 }, { old_start: 55, old_count: 7, new_start: 57, new_count: 7 }] });
// U68 to U76: feedback, moved code, failing checks, search and a stack.
api.moved = [{ from: { path: "src/old/legacy.html", line: 1 }, to: { path: "src/billing/format.ts", line: 1 }, count: 2, reindented: true, in_place: false }];
api.ci = { head: "a".repeat(40), notes: [{ check: "lint", url: "https://github.com/acme/web/actions", failure: true, path: "src/billing/page.ts", start: 7, end: 7, title: "no-unused-vars", message: "'total' is assigned a value but never used." }, { check: "types", url: null, failure: true, path: "src/api.ts", start: 12, end: 14, title: "", message: "TS2322: Type 'string' is not assignable to type 'number'." }] };
api.found = { hits: [{ path: "src/api.ts", line: 3, text: "export async function fetchUsage() {", defines: true }, { path: "src/billing/page.ts", line: 1, text: 'import { fetchUsage } from "../api";', defines: false }, { path: "src/billing/page.ts", line: 5, text: "const usage = await fetchUsage();", defines: false }], files: ["src/usage/fetchUsage.md"], more: false };
api.repoFileImpl = async (p: string) => ({ ok: { Text: p === "src/billing/page.ts" ? page2 : 'import { get } from "./http";\n\nexport async function fetchUsage() {\n  // One page is enough for a month.\n  return get("/usage");\n}\n' } });
api.stack = [[411, "Usage API", true], [412, "Billing page", false], [418, "Invoices as PDF", false]].map(([n, title, reviewed]: any) => ({ node_id: `PR_${n}`, repo_id: 2, repo_full_name: "acme/web", number: n, title, reviewed }));
if (q.get("own")) {
  const open = api.openReviewImpl;
  api.openReviewImpl = async (id: string) => { const r: any = await open(id); if ("ok" in r) r.ok.own = true; return r; };
  api.full = [{ id: "T1", notes: [{ author: "marcus-b", body: "Could this be one call?\n\n```suggestion\n  el.append(heading(\"Billing\"), ...usage.map(line));\n```", at: ago(5), url: "https://github.com/acme/web/pull/412#discussion_r1", whole: true, apply: "C1" }, { author: "priya-r", body: "Yes, I will change it.", at: ago(4), url: null, whole: true, apply: null }] }];
}
if (q.get("moved")) api.submitReviewImpl = async () => ({ error: "Moved" });
api.reviewFileImpl = async (a: string | null, b: string | null) => {
  const [o, n] = [a, b].map((k) => (k ? blobs[k] : "")); const [ol, nl] = [o, n].map((t) => t.split("\n").slice(0, -1));
  const changes: any[] = []; let i = 0, j = 0;
  while (i < ol.length || j < nl.length) {
    if (i < ol.length && ol[i] === nl[j]) { i++; j++; continue; }
    let [di, dj] = [ol.length - i, nl.length - j];
    search: for (let d = 1; d < di + dj; d++) for (let x = 0; x <= d; x++) if (i + x < ol.length && ol[i + x] === nl[j + d - x]) { di = x; dj = d - x; break search; }
    changes.push({ old_start: i, old_count: di, new_start: j, new_count: dj }); i += di; j += dj;
  }
  return { ok: { Text: { old: o, new: n, changes } } };
};
api.reviewImageImpl = async (_p: string, k: string) => { const url = k[0] === "c" ? chart(k === "c2") : `data:image/svg+xml;base64,${btoa(blobs[k])}`; return { ok: { Data: { url, bytes: Math.round(url.length * 0.75) } } }; };
const RP = (id: number, org: string, name: string, over: any = {}) => ({ repo_id: id, org, name, full_name: `${org}/${name}`, default_branch: "main", is_archived: false, local_path: null, clone_target: `/home/tom/code/${org}/${name}`, open_prs: 0, pushed_at: ago(24 * id), contributed: id < 3, ...over });
api.repos = [RP(1, "acme", "api", { local_path: "/home/tom/code/acme/api", open_prs: 5 }), RP(2, "acme", "web", { open_prs: 2 }), RP(3, "acme", "infra"), RP(4, "acme", "legacy-billing", { is_archived: true }), RP(5, "lumen", "docs"), RP(6, "lumen", "sdk", { local_path: "/home/tom/code/lumen/sdk" })];
// U77: a stack of three, one PR beside it, a local branch and a leftover.
const MP = (n: number, title: string, author: string, over: any = {}) => ({ node_id: "PR_" + n, number: n, title, url: "", author, mine: author === "tomheller", draft: false, needs_me: null, conflict: false, ci_failing: false, approved: false, ...over });
const MB = (id: string, name: string, over: any = {}) => ({ id, name, pr: null, old_pr: null, base_only: false, parent: null, ahead: 1, behind: 0, steps_back: null, folder: null, in_clone: false, ...over });
const branchMap = (cloned: boolean, fetched_at: string | null) => {
  const branches = [
    MB("pr:411", "usage-api", { pr: MP(411, "Usage API", "priya-r", { approved: true }), ahead: 4, behind: 9, steps_back: 6 }),
    MB("pr:412", "priya/billing-usage", { pr: MP(412, "Add usage-based billing page", "priya-r", { needs_me: "REVIEW_REQUESTED" }), parent: "pr:411", ahead: 7, behind: 2, folder: "/home/tom/code/acme/web.worktrees/pr-412" }),
    MB("pr:418", "invoices-pdf", { pr: MP(418, "Invoices as PDF", "priya-r", { draft: true }), parent: "pr:412", ahead: 3 }),
    MB("pr:419", "currency", { pr: MP(419, "Show the currency of the account next to every amount, also in the export and the emails", "marcus-b", { ci_failing: true }), parent: "pr:411", ahead: 2 }),
    MB("pr:655", "onboarding", { pr: MP(655, "Rework the onboarding checklist", "tomheller", { needs_me: "CHANGES_REQUESTED", conflict: true }), ahead: 12, behind: 41, steps_back: 23, folder: "/home/tom/code/acme/web", in_clone: true }),
    MB("local:try-cache", "try-cache", { ahead: 2, behind: 60, steps_back: 38, folder: "/home/tom/code/acme/web.worktrees/try-cache" }),
    MB("local:dark-mode", "dark-mode", { ahead: 5, behind: 60, steps_back: 38, old_pr: { number: 301, merged: true } }),
    MB("local:typo", "typo", { ahead: 1, steps_back: 0 }),
  ];
  return { default_branch: "main", cloned, fetched_at, in_main: cloned ? 4 : 0, more: 0, branches: cloned ? branches : branches.filter((b) => b.pr).map((b) => ({ ...b, ahead: null, behind: null, steps_back: null, folder: null })) };
};
const isCloned = (id: number) => !!api.repos.find((r: any) => r.repo_id === id)?.local_path;
api.repoMapImpl = async (id: number) => ({ ok: branchMap(isCloned(id), ago(30)) });
api.refreshMapImpl = async (id: number) => (await new Promise((r) => setTimeout(r, 1500)), { ok: branchMap(isCloned(id), ago(0)) });
api.db = [["acme", true], ["globex", true], ["lumen", true], ["initech", false]].map(([login, enabled]) => ({ login, enabled, personal: false }));
api.repoOrgs = api.db.map((o: any) => ({ login: o.login, enabled: o.enabled, status: o.login === "globex" ? "Failed" : "Loaded", error: o.login === "globex" ? "Forbidden" : null }));
api.status = { ok: [{ scope: "discovery:acme", last_started: ago(1), last_success: ago(1), last_error: null }] };
if (q.get("empty")) {
  const off = q.get("empty") === "orgs";
  api.inbox = { rows: { NeedsMe: [], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 0, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
  api.repos = [];
  api.status = { ok: [] };
  api.db = api.db.map((o: any) => ({ ...o, enabled: o.enabled && !off }));
  api.repoOrgs = api.db.map((o: any) => ({ login: o.login, enabled: o.enabled, status: "NotLoaded", error: null }));
}
const WT = (id: number, path: string, branch: string, over: any = {}) => ({ id, pr_id: null, path, branch, head_sha: "a".repeat(40), created_at: ago(9), pr_closed: false, managed: true, repo: "acme/api", contributed: true, ...over });
const trees = q.get("empty") ? [] : [WT(1, "/home/tom/code/acme/api.worktrees/pr-87", "octoloco/pr-87"), WT(2, "/home/tom/code/acme/api.worktrees/pr-12", "octoloco/pr-12", { pr_closed: true }), WT(3, "/home/tom/code/acme/api-spike", "spike/cache", { managed: false })];
const worktreesApi = { list: async () => trees, scan: async () => ({ clones: 2, found: trees.length, added: 0, removed: 0, unreadable: 0 }), remove: async () => {} };
api.accounts = multi ? [
  { login: "tomheller", active: true, enabled: false, signed_in: true, orgs: ["acme", "lumen"] },
  { login: "tom-work", active: false, enabled: true, signed_in: true, orgs: ["corp"] },
] : [{ login: "tomheller", active: true, enabled: false, signed_in: true, orgs: ["acme", "lumen"] }];
const when = (h: number) => ago(h);
api.getPrDetailImpl = async (id: string) => ({ ok: prDetail({
  summary: prSummary({
    node_id: id, repo_full_name: "acme/web", number: 412, title: "Add usage-based billing page", author_login: "priya-r", head_ref: "priya/billing-usage", base_ref: "main",
    url: "https://github.com/acme/web/pull/412", labels: ["billing", "frontend"], own: id === "PR_655" || !!q.get("own"), staged: id === "PR_412" ? 2 : 0, review_decision: null, ci_state: "SUCCESS", created_at: when(30), remote_updated_at: when(3),
    body: why,
    participants: [],
  }),
  reviews: [
    { id: "r1", author_login: "marcus-b", state: "COMMENTED", commit_sha: null, submitted_at: when(26) },
    { id: "r2", author_login: "jlindqvist", state: "CHANGES_REQUESTED", commit_sha: null, submitted_at: when(8) },
  ],
  events: (([["COMMIT_PUSHED", "priya-r", 30], ["COMMIT_PUSHED", "priya-r", 29], ["REVIEW_REQUESTED", "priya-r", 28], ["FORCE_PUSHED", "priya-r", 7], ["COMMIT_PUSHED", "renovate[bot]", 5], ["COMMIT_PUSHED", "priya-r", 3]]) as [string, string, number][])
    .map(([kind, who, h], i) => ({ id: "e" + i, kind, actor_login: who, actor_is_bot: who.includes("[bot]"), occurred_at: ago(h), head_sha: String(i + 1).repeat(40).slice(0, 40), payload: null })),
  talk,
  threads: [
    { id: "t1", path: "src/lib/billing/usage.ts", line: 48, is_resolved: false, is_outdated: false, fresh: 1, comments: [
      { id: "c1", author_login: "jlindqvist", body: "This sums the whole period on every render. Can we memoise it per project?\n\nFor the larger accounts that is a few thousand rows.", url: null, created_at: ago(8) },
      { id: "c2", author_login: "priya-r", body: "Good catch. I moved it into a derived store, keyed by project id.", url: null, created_at: ago(4) },
    ] },
    { id: "t2", path: "src/routes/billing/Usage.svelte", line: 112, is_resolved: false, is_outdated: true, fresh: 0, comments: [
      { id: "c3", author_login: "marcus-b", body: "Empty state is missing when the account has no usage yet.", url: null, created_at: ago(26) },
    ] },
    { id: "t3", path: "src/lib/billing/csv.ts", line: 9, is_resolved: true, is_outdated: false, fresh: 0, comments: [
      { id: "c4", author_login: "marcus-b", body: "Escape the quotes here, or a project name with a comma breaks the file.", url: null, created_at: ago(27) },
      { id: "c5", author_login: "priya-r", body: "Done in 3f2a1c9.", url: null, created_at: ago(25) },
    ] },
  ],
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

// ?stress=1: chaos data for layout stress tests (very long names, long lists in every section).
if (q.get("stress")) {
  const LONG = "extraordinarily-long-unbroken-identifier-that-refuses-to-wrap-naturally-";
  const words = "Refactor the authentication middleware to support multi-tenant organisation scoped tokens while preserving backwards compatibility with legacy session cookies and the old OAuth callback flow".split(" ");
  const title = (i: number) => (i % 7 === 0 ? LONG.repeat(3) + i : words.slice(0, 6 + (i % 24)).join(" ") + " #" + i);
  const repos = ["acme/api", "very-long-organisation-name-incorporated/service-with-an-absurdly-long-repository-name-v2", "lumen/" + LONG.repeat(2)];
  const reasons = ["REVIEW_REQUESTED", "RE_REVIEW_REQUESTED", "NEW_COMMITS_SINCE_MY_REVIEW", "MENTIONED", "CHANGES_REQUESTED", "CI_FAILING", "MERGE_CONFLICT", "READY_TO_MERGE"];
  const many = Array.from({ length: 600 }, (_, i) => R(1000 + i, reasons[i % reasons.length], "NEEDS_ME", title(i), repos[i % 3], i % 5 === 0 ? "author-" + LONG : "user" + i, i % 200,
    { additions: i * 37, deletions: i * 11, ci_state: ["SUCCESS", "FAILURE", "PENDING", null][i % 4] }));
  const waits = Array.from({ length: 150 }, (_, i) => R(5000 + i, "AWAITING_REVIEWERS", "WAITING", title(i + 3), repos[i % 3], "me", i));
  api.inbox = { rows: { NeedsMe: many, Pinned: [], Waiting: waits, Done: [] }, tally: { needs_me: many.length, pinned: 0, waiting: waits.length, done: 0, snoozed: 0 } };
  api.repos = Array.from({ length: 400 }, (_, i) => RP(100 + i, i % 9 === 0 ? "very-long-organisation-name-incorporated" : "org" + (i % 30), (i % 5 === 0 ? LONG.repeat(2) : "repo-") + i, { open_prs: i % 13, local_path: i % 4 === 0 ? "/home/tom/code/" + LONG.repeat(3) + i : null, is_archived: i % 11 === 0 }));
  api.db = Array.from({ length: 60 }, (_, i) => ({ login: i === 0 ? "tomheller" : i % 4 === 0 ? "very-long-organisation-name-incorporated-" + i : "org-" + i, enabled: i % 2 === 0, personal: i === 0 }));
  api.workspaces = Array.from({ length: 40 }, (_, i) => ({ id: i + 1, name: i % 3 === 0 ? "Workspace " + LONG.repeat(2) + i : "Workspace " + i }));
  api.savedFilters = Array.from({ length: 30 }, (_, i) => ({ id: i + 1, name: i % 3 === 0 ? "Saved filter " + LONG.repeat(2) + i : "Filter " + i, query_json: "{}" }));
  const lorem = (n: number) => Array.from({ length: n }, (_, i) => words[i % words.length]).join(" ");
  api.getPrDetailImpl = async (id: string) => ({ ok: prDetail({
    summary: prSummary({
      node_id: id, repo_full_name: repos[1], number: 4242, title: LONG.repeat(4) + " and a very long title " + lorem(40), author_login: "author-" + LONG,
      head_ref: "feature/" + LONG.repeat(4), base_ref: "release/" + LONG, url: "https://github.com/" + repos[1] + "/pull/4242/files?w=1#diff-" + "a".repeat(120),
      labels: Array.from({ length: 60 }, (_, i) => (i % 5 === 0 ? "label-" + LONG + i : "label " + i)),
      body: Array.from({ length: 80 }, (_, i) => `- item ${i}: ${lorem(30)} ${i % 9 === 0 ? "https://example.com/" + "x".repeat(150) : ""}`).join("\n") + "\n\n```\n" + "const reallyLong = '" + "z".repeat(300) + "';\n```",
      participants: Array.from({ length: 200 }, (_, i) => ({ login: i % 7 === 0 ? "very-long-organisation-name-incorporated/team-" + LONG + i : i % 11 === 0 ? "dependabot-" + LONG + i + "[bot]" : (i % 3 === 0 ? "reviewer-" + LONG + i : "reviewer" + i), role: "REVIEW_REQUESTED", is_team: i % 7 === 0 })),
    }),
    reviews: Array.from({ length: 150 }, (_, i) => ({ id: "rv" + i, author_login: (i % 3 === 0 ? "reviewer-" + LONG + i : "reviewer" + i), state: ["APPROVED", "COMMENTED", "CHANGES_REQUESTED", "DISMISSED", "PENDING"][i % 5], commit_sha: null, submitted_at: ago(i) })),
    check_runs: Array.from({ length: 200 }, (_, i) => ({ id: "c" + i, head_sha: "c".repeat(40), name: (i % 4 === 0 ? "ci / " + LONG.repeat(3) : "job " + i), status: "COMPLETED", conclusion: ["SUCCESS", "FAILURE", "SKIPPED", "NEUTRAL"][i % 4], is_required: i % 3 === 0, details_url: null, completed_at: ago(i % 50) })),
    files: Array.from({ length: 800 }, (_, i) => ({ path: "src/" + (i % 3 === 0 ? LONG.repeat(5) + "/" : "") + "module" + (i % 40) + "/nested/" + "dir/".repeat(i % 6) + "file" + i + ".ts", additions: i * 3, deletions: i, status: ["added", "modified", "removed", "renamed"][i % 4] })),
    files_total: 1500, files_truncated: true, reasons: ["REVIEW_REQUESTED", "CI_FAILING"],
    threads: Array.from({ length: 80 }, (_, i) => ({ id: "t" + i, path: "src/" + LONG.repeat(4) + "/file" + i + ".ts", line: i * 10, is_resolved: i % 3 === 0, is_outdated: i % 5 === 0, fresh: 0,
      comments: Array.from({ length: 1 + (i % 6) }, (_, j) => ({ id: `t${i}c${j}`, author_login: j % 2 ? "reviewer-" + LONG : "bob", body: lorem(20 + ((i + j) * 13) % 120) + (j === 0 ? "\n" + "y".repeat(250) : ""), url: null, created_at: ago(i + j) })) })),
    comments: Array.from({ length: 80 }, (_, i) => ({ id: "cm" + i, author_login: "commenter-" + LONG, body: lorem(30 + (i * 7) % 90), url: null, created_at: ago(i) })),
    events: Array.from({ length: 400 }, (_, i) => ({ id: "e" + i, kind: ["COMMIT_PUSHED", "REVIEW_SUBMITTED", "COMMENTED", "LABELED"][i % 4], actor_login: i % 3 === 0 ? "actor-" + LONG : "actor" + i, actor_is_bot: i % 9 === 0, occurred_at: ago(i), head_sha: (i % 4 === 0 ? String(i % 10).repeat(40) : null), payload: null })),
  }) });
}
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
mount(App, { target: document.getElementById("app")!, props: { api, updates, worktreesApi } });
installLinkGuard();
