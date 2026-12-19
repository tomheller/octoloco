// The detail actions offer the same worktree flow as the w key.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { createViewedStore } from "../../stores/viewed";
import InboxDetail from "../InboxDetail.svelte";
import { inboxRow, prDetail } from "../fixtures";

describe("the Worktree button in the detail actions", () => {
  it("starts the worktree flow for the open row, and is absent when not wired", async () => {
    const onworktree = vi.fn();
    const row = inboxRow({ node_id: "PR_D" });
    const load = vi.fn(async () => ({ ok: prDetail() }));
    const { unmount } = render(InboxDetail, { row, viewed: createViewedStore({ now: () => 0 }), load });
    expect(screen.queryByTestId("detail-worktree")).toBeNull();
    unmount();
    render(InboxDetail, { row, viewed: createViewedStore({ now: () => 0 }), load, onworktree });
    await fireEvent.click(screen.getByTestId("detail-worktree"));
    expect(onworktree).toHaveBeenCalledWith(row);
  });
});
