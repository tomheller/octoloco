// U13, U28, U29: the Worktrees view and the cleanup suggestion are wired into the app.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { inboxRow, prDetail, prSummary } from "../inbox/fixtures";
import { mockApi } from "../shell/mockApi";
import type { WorktreesApi } from "./wiring";

const WT = [
  { id: 1, pr_id: "PR_A", path: "/wt/acme/web/pr-11", branch: "octoloco/pr-11", head_sha: "aaa", created_at: "2026-12-01T00:00:00Z", pr_closed: false },
  { id: 2, pr_id: null, path: "/wt/acme/api/pr-12", branch: "octoloco/pr-12", head_sha: "bbb", created_at: "2026-12-01T00:00:00Z", pr_closed: false },
];

function doubles(refuse?: string) {
  const removed: number[] = [];
  const wt: WorktreesApi = {
    list: async () => WT.filter((w) => !removed.includes(w.id)),
    remove: async (id) => {
      if (refuse) throw refuse;
      removed.push(id);
    },
  };
  return { wt, removed };
}

async function boot(wt: WorktreesApi, state = "OPEN") {
  const api = mockApi();
  const A = inboxRow({ node_id: "PR_A", number: 11, title: "Fix login redirect", repo_full_name: "acme/web" });
  api.inbox = { rows: { NeedsMe: [A], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0 } };
  api.getPrDetail = async () => ({ ok: prDetail({ summary: prSummary({ node_id: "PR_A", state }) }) });
  render(App, { api, worktreesApi: wt });
  await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
}

describe("U13/U28/U29: worktree wiring", () => {
  it("clause 1: the sidebar Worktrees entry shows Manager listing recorded worktrees", async () => {
    await boot(doubles().wt);
    await fireEvent.click(screen.getByRole("link", { name: /Worktrees/ }));
    await waitFor(() => expect(screen.getAllByTestId("worktree-row")).toHaveLength(2));
    expect(screen.getByTestId("worktree-list").textContent).toContain("/wt/acme/web/pr-11");
  });

  it("clause 2: removing a dirty worktree is refused with a message", async () => {
    const { wt, removed } = doubles("Dirty");
    await boot(wt);
    await fireEvent.click(screen.getByRole("link", { name: /Worktrees/ }));
    await waitFor(() => expect(screen.getAllByTestId("worktree-row")).toHaveLength(2));
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[0]);
    await fireEvent.click(screen.getByRole("button", { name: "Confirm remove" }));
    expect(await screen.findByText(/has uncommitted changes and was not removed/)).toBeTruthy();
    expect(removed).toEqual([]);
    expect(screen.getAllByTestId("worktree-row")).toHaveLength(2);
  });

  it("clause 3: a merged PR with a worktree shows CleanupSuggestion in its detail", async () => {
    await boot(doubles().wt, "MERGED");
    await fireEvent.keyDown(window, { key: "Enter" });
    const opts = screen.getAllByRole("option");
    await fireEvent.click(opts[0]);
    await fireEvent.keyDown(opts[0], { key: "Enter" });
    expect(await screen.findByTestId("cleanup-suggestion")).toBeTruthy();
  });

  it("an open PR shows no suggestion", async () => {
    await boot(doubles().wt, "OPEN");
    const opts = screen.getAllByRole("option");
    await fireEvent.click(opts[0]);
    await fireEvent.keyDown(opts[0], { key: "Enter" });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    expect(screen.queryByTestId("cleanup-suggestion")).toBeNull();
  });
});
