// W10: unmapped repositories offer Locate clone and a git clone (over SSH) helper.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { inboxRow } from "../inbox/fixtures";
import { mockApi } from "../shell/mockApi";
import LocateClone from "./LocateClone.svelte";

function setup(localPath: string | null = null, picked: string | null = "/home/tom/src/web") {
  const saved: Array<[number, string]> = [];
  render(LocateClone, {
    repoId: 7,
    repoFullName: "acme/web",
    localPath,
    setRepoLocalPath: async (id: number, p: string) => {
      saved.push([id, p]);
      return null;
    },
    pickDirectory: async () => picked,
  });
  return { saved };
}

describe("W10: Locate clone", () => {
  it("clause 1: a repo with no local_path has the worktree action disabled with a reason", () => {
    setup();
    expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByTestId("worktree-reason").textContent).toContain("acme/web has no local clone");
  });

  it("a mapped repo has the action enabled and no banner", () => {
    setup("/home/tom/src/web");
    expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(false);
    expect(screen.queryByTestId("clone-banner")).toBeNull();
  });

  it("clause 2: Locate clone sets the path through set_repo_local_path", async () => {
    const { saved } = setup();
    await fireEvent.click(screen.getByRole("button", { name: "Locate clone" }));
    await waitFor(() => expect(saved).toEqual([[7, "/home/tom/src/web"]]));
    await waitFor(() => expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(false));
  });

  it("a cancelled picker saves nothing", async () => {
    const { saved } = setup(null, null);
    await fireEvent.click(screen.getByRole("button", { name: "Locate clone" }));
    await Promise.resolve();
    expect(saved).toEqual([]);
    expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(true);
  });

  it("clause 3: the banner shows the git clone command over SSH for that repo", () => {
    setup();
    expect(screen.getByTestId("clone-command").textContent).toBe("git clone git@github.com:acme/web.git");
  });
});

describe("W10: locate clone wiring in the open flow", () => {
  it("locate clone wiring: an uncloned repo shows LocateClone and the real command is called", async () => {
    const api = mockApi();
    api.settings = { ...api.settings, worktree_root: "/home/me/worktrees" };
    const row = inboxRow({ node_id: "PR_A", repo_id: 7, number: 11, title: "Fix login redirect", repo_full_name: "acme/web" });
    api.inbox = { rows: { NeedsMe: [row], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    let first = true;
    api.openWorktreeImpl = async (prId) => {
      if (first) {
        first = false;
        return { error: "NotCloned" };
      }
      return { ok: { id: 1, pr_id: prId, path: "/wt/PR_A", branch: "b", head_sha: "h", created_at: "t", pr_closed: false, managed: true, repo: "acme/web", contributed: false } };
    };
    render(App, { api });
    await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
    await fireEvent.keyDown(window, { key: "j" });
    await fireEvent.keyDown(window, { key: "w" });
    await fireEvent.click(await screen.findByRole("button", { name: "Open" }));

    expect((await screen.findByTestId("clone-command")).textContent).toBe("git clone git@github.com:acme/web.git");
    expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.input(screen.getByLabelText("Clone directory"), { target: { value: "/home/me/src/web" } });
    await fireEvent.click(screen.getByRole("button", { name: "Locate clone" }));
    await waitFor(() => expect(api.setRepoLocalPathCalls).toEqual([[7, "/home/me/src/web"]]));
    await waitFor(() => expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(screen.getByTestId("worktree-action"));
    await waitFor(() => expect(api.openWorktreeCalls).toEqual(["PR_A", "PR_A"]));
  });

  it("Clone it here clones the repo into the code root, then opens the worktree next to it", async () => {
    const api = mockApi();
    api.settings = { ...api.settings, worktree_root: "/home/me/code" };
    const row = inboxRow({ node_id: "PR_A", repo_id: 7, number: 11, title: "Fix login redirect", repo_full_name: "acme/web" });
    api.inbox = { rows: { NeedsMe: [row], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    api.repos = [{ repo_id: 7, org: "acme", name: "web", full_name: "acme/web", default_branch: "main", is_archived: false, local_path: null, clone_target: "/home/me/code/acme/web", open_prs: 1, pushed_at: null, contributed: false }];
    let first = true;
    api.openWorktreeImpl = async (prId) => {
      if (first) {
        first = false;
        return { error: "NotCloned" };
      }
      return { ok: { id: 1, pr_id: prId, path: "/home/me/code/acme/web.worktrees/pr-11", branch: "b", head_sha: "h", created_at: "t", pr_closed: false, managed: true, repo: "acme/web", contributed: false } };
    };
    render(App, { api });
    await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
    await fireEvent.keyDown(window, { key: "j" });
    await fireEvent.keyDown(window, { key: "w" });
    await fireEvent.click(await screen.findByRole("button", { name: "Open" }));
    const here = await screen.findByTestId("clone-here");
    expect(here.parentElement!.textContent).toContain("/home/me/code/acme/web");
    await fireEvent.click(here);
    await waitFor(() => expect(api.cloneRepoCalls).toEqual([7]));
    await waitFor(() => expect(api.openWorktreeCalls).toEqual(["PR_A", "PR_A"]));
  });
});
