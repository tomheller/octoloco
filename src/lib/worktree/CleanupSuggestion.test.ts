// U29: merged or closed PRs with a live worktree suggest clean-up; the user
// confirms before anything is removed.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import CleanupSuggestion from "./CleanupSuggestion.svelte";

describe("U29: clean up suggestion", () => {
  it.each(["MERGED", "CLOSED"] as const)("shows for a %s PR with a live worktree", (prState) => {
    render(CleanupSuggestion, { prState, hasWorktree: true, onconfirm: () => {} });
    expect(screen.getByTestId("cleanup-suggestion").textContent).toContain("Clean up its worktree?");
  });

  it("does not show for an open PR or without a worktree", () => {
    const { unmount } = render(CleanupSuggestion, { prState: "OPEN", hasWorktree: true, onconfirm: () => {} });
    expect(screen.queryByTestId("cleanup-suggestion")).toBeNull();
    unmount();
    render(CleanupSuggestion, { prState: "MERGED", hasWorktree: false, onconfirm: () => {} });
    expect(screen.queryByTestId("cleanup-suggestion")).toBeNull();
  });

  it("removes nothing until the user confirms", async () => {
    const calls: string[] = [];
    render(CleanupSuggestion, { prState: "MERGED", hasWorktree: true, onconfirm: () => calls.push("remove") });
    await fireEvent.click(screen.getByRole("button", { name: "Clean up?" }));
    expect(calls).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Remove worktree" }));
    expect(calls).toEqual(["remove"]);
  });

  it("keeping the worktree after asking calls nothing", async () => {
    const calls: string[] = [];
    render(CleanupSuggestion, { prState: "CLOSED", hasWorktree: true, onconfirm: () => calls.push("remove") });
    await fireEvent.click(screen.getByRole("button", { name: "Clean up?" }));
    await fireEvent.click(screen.getByRole("button", { name: "Keep" }));
    expect(calls).toEqual([]);
    expect(screen.getByRole("button", { name: "Clean up?" })).toBeTruthy();
  });
});
