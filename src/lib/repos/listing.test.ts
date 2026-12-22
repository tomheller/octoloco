// U56: sorting and filtering the Repos and Worktrees lists.
import { describe, expect, it } from "vitest";
import { showRepo, showTree, sortRepos, sortTrees } from "./listing";

const repo = (name: string, over = {}) => ({ name, local_path: null as string | null, contributed: false, pushed_at: null as string | null, open_prs: 0, ...over });
const repos = [
  repo("web", { pushed_at: "2026-12-02T00:00:00Z", open_prs: 1 }),
  repo("api", { local_path: "/c/api", contributed: true, pushed_at: "2026-12-01T00:00:00Z", open_prs: 3 }),
  repo("docs"),
];
const names = (rs: { name: string }[]) => rs.map((r) => r.name);

describe("repos (U56)", () => {
  it("shows cloned, not cloned or contributed to", () => {
    expect(names(repos.filter((r) => showRepo(r, "cloned")))).toEqual(["api"]);
    expect(names(repos.filter((r) => showRepo(r, "uncloned")))).toEqual(["web", "docs"]);
    expect(names(repos.filter((r) => showRepo(r, "contributed")))).toEqual(["api"]);
    expect(repos.filter((r) => showRepo(r, "all"))).toHaveLength(3);
  });

  it("keeps the listed order by name; sorts by last push or open PRs, never-pushed last", () => {
    expect(names(sortRepos(repos, "name"))).toEqual(["web", "api", "docs"]);
    expect(names(sortRepos(repos, "pushed"))).toEqual(["web", "api", "docs"]);
    expect(names(sortRepos(repos, "prs"))).toEqual(["api", "web", "docs"]);
  });
});

const tree = (id: number, over = {}) => ({ id, repo: "a/x", branch: "b", contributed: false, pr_closed: false, managed: true, created_at: "2026-12-01T00:00:00Z", ...over });
const trees = [
  tree(1, { repo: "a/z", branch: "alpha", contributed: true }),
  tree(2, { branch: "gamma", pr_closed: true, created_at: "2026-12-03T00:00:00Z" }),
  tree(3, { branch: "beta", managed: false }),
];
const ids = (ws: { id: number }[]) => ws.map((w) => w.id);

describe("worktrees (U56)", () => {
  it("shows contributed, closed or own ones", () => {
    expect(ids(trees.filter((w) => showTree(w, "contributed")))).toEqual([1]);
    expect(ids(trees.filter((w) => showTree(w, "closed")))).toEqual([2]);
    expect(ids(trees.filter((w) => showTree(w, "own")))).toEqual([3]);
  });

  it("sorts by repo, recently added or branch", () => {
    expect(ids(sortTrees(trees, "added"))).toEqual([2, 3, 1]);
    expect(ids(sortTrees(trees, "repo"))).toEqual([2, 3, 1]);
    expect(ids(sortTrees(trees, "branch"))).toEqual([1, 3, 2]);
  });
});
