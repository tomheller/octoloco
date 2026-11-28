// U28: the Worktree Manager lists every recorded worktree; removing one needs
// confirmation and a clean-status check.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Manager from "./Manager.svelte";

const worktrees = [
  { id: 1, path: "/home/tom/worktrees/api/pr-1", branch: "octoloco/pr-1", head_sha: "aaa" },
  { id: 2, path: "/home/tom/worktrees/api/pr-2", branch: "octoloco/pr-2", head_sha: "bbb" },
  { id: 3, path: "/home/tom/worktrees/web/pr-3", branch: "octoloco/pr-3", head_sha: "ccc" },
];

function setup(clean = true) {
  const removed: string[] = [];
  const checked: string[] = [];
  render(Manager, {
    worktrees,
    isClean: async (path: string) => {
      checked.push(path);
      return clean;
    },
    onremove: async (path: string) => {
      removed.push(path);
    },
  });
  return { removed, checked };
}

describe("U28: Worktree Manager", () => {
  it("lists every recorded worktree", () => {
    setup();
    const rows = screen.getAllByTestId("worktree-row");
    expect(rows).toHaveLength(3);
    expect(rows[0].textContent).toContain("/home/tom/worktrees/api/pr-1");
    expect(rows[2].textContent).toContain("octoloco/pr-3");
  });

  it("removing needs confirmation: the first click removes nothing", async () => {
    const { removed, checked } = setup();
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[1]);
    expect(screen.getByRole("alert").textContent).toContain("/home/tom/worktrees/api/pr-2");
    expect(removed).toEqual([]);
    expect(checked).toEqual([]);
  });

  it("confirming runs the dirty check, then removes a clean worktree", async () => {
    const { removed, checked } = setup(true);
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[1]);
    await fireEvent.click(screen.getByRole("button", { name: "Confirm remove" }));
    await waitFor(() => expect(removed).toEqual(["/home/tom/worktrees/api/pr-2"]));
    expect(checked).toEqual(["/home/tom/worktrees/api/pr-2"]);
  });

  it("a dirty worktree is not removed even after confirmation", async () => {
    const { removed } = setup(false);
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[0]);
    await fireEvent.click(screen.getByRole("button", { name: "Confirm remove" }));
    await waitFor(() => expect(screen.getByRole("status").textContent).toContain("uncommitted changes"));
    expect(removed).toEqual([]);
  });
});
