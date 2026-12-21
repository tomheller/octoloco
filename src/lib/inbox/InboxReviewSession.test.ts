// U21 part 2: the Inbox screen opens the focused review session.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { Bucket, InboxRow_Serialize } from "../bindings";
import { inboxRow, prDetail } from "./fixtures";
import Inbox from "./Inbox.svelte";
import type { InboxScreenState } from "./screen";

const NOW = Date.parse("2026-11-18T13:00:00Z");
const A = inboxRow({ node_id: "PR_A", number: 11, title: "Alpha" });
const B = inboxRow({ node_id: "PR_B", number: 12, title: "Beta" });
const C = inboxRow({ node_id: "PR_C", number: 13, title: "Gamma" });
const W = inboxRow({ node_id: "PR_W", number: 14, title: "Waiting one", bucket: "WAITING", reason: "AUTHOR_WAITING" });

function state(needs: InboxRow_Serialize[], waiting: InboxRow_Serialize[] = []): InboxScreenState {
  const rows = { NeedsMe: needs, Waiting: waiting } as unknown as Record<Bucket, InboxRow_Serialize[]>;
  return {
    status: "loaded",
    error: null,
    data: { tally: { needs_me: needs.length, waiting: waiting.length } as never, rows },
  };
}

function setup(inbox: InboxScreenState) {
  const loadDetail = vi.fn(async () => ({ ok: prDetail() }));
  const onopen = vi.fn();
  render(Inbox, { inbox, now: NOW, viewportHeight: 600, onopen, loadDetail });
  return { loadDetail, onopen };
}
const click = (n: string) => fireEvent.click(screen.getByRole("button", { name: n }));
const slotId = () => screen.getByTestId("detail-slot").dataset.id;

describe("Inbox review session entry", () => {
  it("shows the Review session button only when Needs-me rows exist", () => {
    setup(state([A]));
    expect(screen.getByRole("button", { name: "Review session" })).toBeTruthy();
  });

  it("has no Review session button without Needs-me rows", () => {
    setup(state([], [W]));
    expect(screen.queryByRole("button", { name: "Review session" })).toBeNull();
  });

  it("the picker leaves out PRs of muted repos", async () => {
    const m = inboxRow({ node_id: "PR_M", number: 15, title: "Muted one", repo_full_name: "muted/repo" });
    const loadDetail = vi.fn(async () => ({ ok: prDetail() }));
    render(Inbox, { inbox: state([A, m]), muted: ["muted/repo"], now: NOW, viewportHeight: 600, loadDetail });
    await click("Review session");
    const section = screen.getByLabelText("Review session");
    expect(within(section).getByLabelText(/Alpha/)).toBeTruthy();
    expect(within(section).queryByLabelText(/Muted one/)).toBeNull();
  });

  it("the picker lists only Needs-me PRs", async () => {
    setup(state([A, B], [W]));
    await click("Review session");
    const section = screen.getByLabelText("Review session");
    expect(within(section).getByLabelText(/Alpha/)).toBeTruthy();
    expect(within(section).getByLabelText(/Beta/)).toBeTruthy();
    expect(within(section).queryByText(/Waiting one/)).toBeNull();
    expect(screen.queryByTestId("inbox-row")).toBeNull();
  });

  it("starting opens the first queued PR and navigation stays in the queue", async () => {
    const { onopen } = setup(state([A, B, C], [W]));
    await click("Review session");
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await fireEvent.click(screen.getByLabelText(/Gamma/));
    await click("Start session");
    expect(slotId()).toBe("PR_A");
    await click("Next");
    expect(slotId()).toBe("PR_C");
    expect((screen.getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(true);
    expect(onopen.mock.calls.map((c) => c[0])).toEqual(["PR_A", "PR_C"]);
  });

  it("ending shows the counts and Close returns the normal list", async () => {
    setup(state([A, B]));
    await click("Review session");
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await click("Start session");
    await click("Done");
    await click("End session");
    expect(screen.getByTestId("session-completed").textContent).toBe("Completed: 1");
    expect(screen.getByTestId("session-skipped").textContent).toBe("Skipped: 0");
    await click("Close");
    expect(screen.getAllByTestId("inbox-row").length).toBeGreaterThan(0);
    expect(screen.queryByTestId("session-completed")).toBeNull();
  });

  it("makes no detail loads beyond the opened PRs", async () => {
    const { loadDetail } = setup(state([A, B, C]));
    await click("Review session");
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await fireEvent.click(screen.getByLabelText(/Beta/));
    await click("Start session");
    await waitFor(() => expect(loadDetail).toHaveBeenCalledTimes(1));
    await click("Next");
    await waitFor(() => expect(loadDetail).toHaveBeenCalledTimes(2));
    expect(loadDetail.mock.calls.map((c) => (c as unknown[])[0])).toEqual(["PR_A", "PR_B"]);
  });
  it("the session's Done marks the PR done in the inbox and moves to the next one", async () => {
    const markDone = vi.fn(async (_id: string) => ({ ok: "tok" }));
    const actionsApi = {
      markDone,
      snooze: vi.fn(async () => ({ ok: "tok" })),
      pin: vi.fn(async () => ({ ok: "tok" })),
      unpin: vi.fn(async () => ({ ok: "tok" })),
      undo: vi.fn(async () => ({ ok: null })),
    };
    const loadDetail = vi.fn(async () => ({ ok: prDetail() }));
    render(Inbox, { inbox: state([A, B]), actionsApi: actionsApi as never, now: NOW, viewportHeight: 600, loadDetail });
    await click("Review session");
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await fireEvent.click(screen.getByLabelText(/Beta/));
    await click("Start session");
    expect(slotId()).toBe("PR_A");
    await click("Done");
    await waitFor(() => expect(slotId()).toBe("PR_B"));
    expect(markDone).toHaveBeenCalledWith("PR_A");
    expect(screen.getByTestId("session-position").textContent).toBe("2 of 2");
  });
});
