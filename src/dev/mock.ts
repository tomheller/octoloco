// Dev-only harness (pnpm dev:mock): the real App on mock data, no Tauri.
// Query: ?dark=1 forces dark, ?zero=1 shows inbox zero.
import "@fontsource-variable/inter";
import "@fontsource-variable/jetbrains-mono";
import "../app.css";
import { mount } from "svelte";
import App from "../App.svelte";
import { mockApi } from "../lib/shell/mockApi";
import { inboxRow, prDetail, prSummary } from "../lib/inbox/fixtures";
const q = new URLSearchParams(location.search);
localStorage.setItem("octoloco.firstRunDone", "1");
if (q.get("dark")) localStorage.setItem("octoloco.theme", "dark"); else localStorage.removeItem("octoloco.theme");
const api: any = mockApi();
const R = (n: number, reason: string, bucket: string, over: any = {}) =>
  inboxRow({ node_id: "PR_" + n, number: n, title: over.title ?? `Change number ${n}`, reason, bucket, repo_full_name: over.repo ?? "acme/api", author_login: over.author ?? "carol", ...over });
const needs = [
  R(101, "REVIEW_REQUESTED", "NEEDS_ME", { title: "Add billing page", ci_state: "SUCCESS" }),
  R(102, "RE_REVIEW_REQUESTED", "NEEDS_ME", { ci_state: "PENDING", additions: 120, deletions: 40 }),
  R(103, "NEW_COMMITS_SINCE_MY_REVIEW", "NEEDS_ME"),
  R(104, "MENTIONED", "NEEDS_ME", { author: "dependabot[bot]" }),
  R(105, "CHANGES_REQUESTED", "NEEDS_ME", { review_decision: "CHANGES_REQUESTED" }),
  R(106, "CI_FAILING", "NEEDS_ME", { ci_state: "FAILURE" }),
  R(107, "MERGE_CONFLICT", "NEEDS_ME"),
  R(108, "READY_TO_MERGE", "NEEDS_ME", { review_decision: "APPROVED" }),
];
const wait = [R(201, "AWAITING_REVIEWERS", "WAITING"), R(202, "DRAFT", "WAITING", { is_draft: true })];
api.inbox = { rows: { NeedsMe: q.get("zero") ? [] : needs, Pinned: [], Waiting: wait, Done: [R(301, "REVIEW_REQUESTED", "NEEDS_ME")] },
  tally: { needs_me: q.get("zero") ? 0 : needs.length, pinned: 0, waiting: 2, done: 1 } };
const RP = (id: number, org: string, name: string, over: any = {}) => ({ repo_id: id, org, name, full_name: `${org}/${name}`, default_branch: "main", is_archived: false, local_path: null, clone_target: `/home/tom/code/${org}/${name}`, open_prs: 0, ...over });
api.repos = [RP(1, "acme", "api", { local_path: "/home/tom/code/acme/api", open_prs: 5 }), RP(2, "acme", "web", { open_prs: 2 }), RP(3, "acme", "infra"), RP(4, "acme", "legacy-billing", { is_archived: true }), RP(5, "lumen", "docs"), RP(6, "lumen", "sdk", { local_path: "/home/tom/code/lumen/sdk" })];
api.accounts = [
  { login: "tomheller", active: true, enabled: false, signed_in: true, orgs: ["acme", "lumen"] },
  { login: "tom-work", active: false, enabled: true, signed_in: true, orgs: ["corp"] },
];
api.getPrDetailImpl = async (id: string) => ({ ok: prDetail({ summary: prSummary({ node_id: id, title: "Add billing page" }) }) });
mount(App, { target: document.getElementById("app")!, props: { api } });
