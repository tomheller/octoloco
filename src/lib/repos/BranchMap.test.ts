import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MapBranch_Serialize, RepoMap_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import BranchMap from "./BranchMap.svelte";
import Repos from "./Repos.svelte";

afterEach(() => localStorage.clear());

const pr = (n: number, over: object = {}) => ({ node_id: `PR_${n}`, number: n, title: `Part ${n}`, url: "", author: "ann", mine: false, draft: false, needs_me: null, conflict: false, ci_failing: false, approved: false, ...over });
const B = (id: string, over: Partial<MapBranch_Serialize> = {}): MapBranch_Serialize => ({ id, name: id, pr: null, old_pr: null, base_only: false, parent: null, ahead: 1, behind: 0, steps_back: 0, folder: null, in_clone: false, ...over });
const map = (over: Partial<RepoMap_Serialize> = {}): RepoMap_Serialize => ({
  default_branch: "main", cloned: true, fetched_at: new Date().toISOString(), in_main: 0, more: 0,
  branches: [B("pr:1", { pr: pr(1), behind: 6, steps_back: 6 }), B("pr:2", { pr: pr(2, { needs_me: "REVIEW_REQUESTED" }), parent: "pr:1", behind: 2, steps_back: null }), B("local:try", { name: "try", folder: "/w/try" })],
  ...over,
});
const repo = { repo_id: 1, full_name: "acme/web" };

describe("branch map (U77)", () => {
  it("shows what builds on what and how far behind, and opens or reviews a PR", async () => {
    const api = mockApi();
    api.repoMapImpl = async () => ({ ok: map() });
    const [onopen, onreview, onclose] = [vi.fn(), vi.fn(), vi.fn()];
    render(BranchMap, { api, repo, onopen, onreview, onclose });
    await waitFor(() => expect(screen.getAllByTestId("map-row")).toHaveLength(5));
    const text = screen.getAllByTestId("map-row").map((r) => r.textContent!.replace(/\s+/g, " "));
    expect(text[0]).toContain("main");
    expect(text[1]).toContain("No PR");
    expect(text[2]).toContain("6 changes earlier");
    expect(text[3]).toContain("2 behind #1");
    expect(text[3]).toContain("Review requested");
    expect(text[4]).toContain("6 behind main");
    // Fetched just now: not again.
    expect(api.mapRefreshes).toEqual([]);

    const at = screen.getByTestId("branch-map");
    await fireEvent.keyDown(at, { key: "j" });
    await fireEvent.keyDown(document.activeElement!, { key: "r" });
    expect(onreview.mock.calls[0][0].number).toBe(2);
    await fireEvent.click(screen.getByText("Part 1"));
    expect(onopen.mock.calls[0][0].number).toBe(1);
    await fireEvent.click(screen.getByTestId("map-show-needs"));
    expect(screen.queryByText("try")).toBeNull();
    await fireEvent.keyDown(at, { key: "Escape" });
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("fetches when it is old, and keeps the map when that fails", async () => {
    const api = mockApi();
    api.repoMapImpl = async () => ({ ok: map({ fetched_at: "2026-01-01T00:00:00Z" }) });
    api.refreshMapImpl = async () => ({ error: "Fetch" });
    render(BranchMap, { api, repo, onopen: () => {}, onreview: () => {}, onclose: () => {} });
    expect((await screen.findByRole("alert")).textContent).toContain("could not be reached");
    expect(api.mapRefreshes).toEqual([1]);
    expect(screen.getByText("try")).toBeTruthy();
  });

  it("never fetches for a repo without a clone, and says what a clone adds", async () => {
    const api = mockApi();
    api.repoMapImpl = async () => ({ ok: map({ cloned: false, fetched_at: null, branches: [] }) });
    render(BranchMap, { api, repo, onopen: () => {}, onreview: () => {}, onclose: () => {} });
    await screen.findByText(/Clone this repo to see/);
    expect(api.mapRefreshes).toEqual([]);
    expect(screen.queryByTestId("map-fetch")).toBeNull();
  });

  it("reads what is stored again after a sync", async () => {
    const api = mockApi();
    let me: string | null = "REVIEW_REQUESTED";
    api.repoMapImpl = async () => ({ ok: map({ branches: [B("pr:2", { pr: pr(2, { needs_me: me }) })] }) });
    render(BranchMap, { api, repo, onopen: () => {}, onreview: () => {}, onclose: () => {} });
    await screen.findByText("Review requested");
    me = null;
    api.emitDone({ ok: true } as never);
    await waitFor(() => expect(screen.queryByText("Review requested")).toBeNull());
    expect(api.mapRefreshes).toEqual([]);
  });

  it("opens from a repo's row", async () => {
    const api = mockApi();
    api.repos = [{ repo_id: 1, org: "acme", name: "web", full_name: "acme/web", default_branch: "main", is_archived: false, local_path: null, clone_target: "/c/acme/web", open_prs: 1, pushed_at: null, contributed: false }];
    const onmap = vi.fn();
    render(Repos, { api, onmap });
    await fireEvent.click(await screen.findByLabelText("Branch map of acme/web"));
    expect(onmap.mock.calls[0][0].repo_id).toBe(1);
  });
});
