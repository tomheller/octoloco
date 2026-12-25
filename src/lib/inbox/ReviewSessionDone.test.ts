// U50: the session follows what happens to the PR it is on. Marking a PR done
// (or snoozing it) from the detail pane moves the session on, the session's own
// Done button does the same Done as the row key, and the summary still names a
// PR that left the Needs-me list while the session ran.
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { inboxRow } from "./fixtures";
import ReviewSession from "./ReviewSession.svelte";
import type { SessionState } from "./sessionState";

const A = inboxRow({ node_id: "PR_A", number: 1, title: "Alpha" });
const B = inboxRow({ node_id: "PR_B", number: 2, title: "Beta" });
const C = inboxRow({ node_id: "PR_C", number: 3, title: "Gamma" });

const click = (n: string | RegExp) => fireEvent.click(screen.getByRole("button", { name: n }));
const current = () => screen.getByTestId("session-current").textContent;

async function start(props: Record<string, unknown> = {}) {
  const view = render(ReviewSession, { props: { rows: [A, B, C], ...props } });
  await fireEvent.click(screen.getByLabelText(/Alpha/));
  await fireEvent.click(screen.getByLabelText(/Beta/));
  await fireEvent.click(screen.getByLabelText(/Gamma/));
  await click("Start session");
  return view;
}

describe("a PR dealt with outside the session", () => {
  it("done on the current PR moves the session to the next one and counts it", async () => {
    const { component } = await start();
    expect(current()).toContain("Alpha");
    component.handled("PR_A", "done");
    await Promise.resolve();
    expect(current()).toContain("Beta");
    expect(screen.getByTestId("session-position").textContent).toBe("2 of 3");
  });

  it("snoozing the current PR counts it as skipped and moves on", async () => {
    const { component } = await start();
    component.handled("PR_A", "skipped");
    await click("End session");
    expect(screen.getByTestId("session-skipped").textContent).toBe("Skipped: 1");
  });

  it("done on a PR that is not the current one counts it without moving", async () => {
    const { component } = await start();
    component.handled("PR_C", "done");
    await Promise.resolve();
    expect(current()).toContain("Alpha");
    await click("End session");
    expect(screen.getByTestId("session-completed").textContent).toBe("Completed: 1");
  });

  it("ignores a PR that is not in the session, and anything before it starts", async () => {
    const view = render(ReviewSession, { props: { rows: [A, B] } });
    view.component.handled("PR_A", "done");
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await click("Start session");
    view.component.handled("PR_X", "done");
    await click("End session");
    expect(screen.getByTestId("session-completed").textContent).toBe("Completed: 0");
  });

  it("is idempotent: the same PR reported twice counts once", async () => {
    const { component } = await start();
    component.handled("PR_A", "done");
    component.handled("PR_A", "done");
    await Promise.resolve();
    expect(current()).toContain("Beta");
    await click("End session");
    expect(screen.getByTestId("session-completed").textContent).toBe("Completed: 1");
  });
});

describe("the session's Done button", () => {
  it("marks the PR done in the inbox and then moves on", async () => {
    const ondone = vi.fn(async (_id: string) => true);
    // The inbox reports back through `handled`, as Inbox does after its own Done.
    const view = await start({ ondone: async (id: string) => { await ondone(id); view.component.handled(id, "done"); return true; } });
    await click("Done");
    expect(ondone).toHaveBeenCalledWith("PR_A");
    expect(current()).toContain("Beta");
  });

  it("stays on the PR when the inbox could not mark it done", async () => {
    await start({ ondone: async () => false });
    await click("Done");
    expect(current()).toContain("Alpha");
  });

  it("without an inbox behind it, only records the result, as before", async () => {
    await start();
    await click("Done");
    expect(current()).toContain("Beta");
  });
});

describe("the summary of a PR that left the list", () => {
  it("still names it, with its number and title", async () => {
    const view = await start();
    // Alpha was marked done elsewhere and has left the Needs-me list.
    view.component.handled("PR_A", "done");
    await view.rerender({ rows: [B, C] });
    await click("End session");
    const lines = screen.getAllByTestId("session-spent").map((e) => e.textContent ?? "");
    expect(lines[0]).toContain("#1 Alpha");
    expect(lines[0]).not.toContain("#?");
    expect(screen.getAllByTestId("session-spent")[0].getAttribute("data-mark")).toBe("done");
  });

  it("keeps showing the current PR if it leaves the list while it is on screen", async () => {
    const view = await start();
    await view.rerender({ rows: [B, C] });
    expect(current()).toContain("Alpha");
  });
});

describe("the review view in a session (U67)", () => {
  it("opens each PR's changes as the session lands on it, unless turned off", async () => {
    localStorage.clear();
    const onread = vi.fn();
    await start({ onread });
    expect(onread.mock.calls).toEqual([["PR_A", A]]);
    await click("Next");
    expect(onread).toHaveBeenLastCalledWith("PR_B", B);
    cleanup();
    render(ReviewSession, { props: { rows: [A], onread } });
    await fireEvent.click(screen.getByTestId("session-read"));
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await click("Start session");
    expect(onread).toHaveBeenCalledTimes(2);
    localStorage.clear();
  });

  it("opens a PR that has left Needs me as it was", async () => {
    localStorage.clear();
    const [onread, onselect] = [vi.fn(), vi.fn()];
    const view = await start({ onread, onselect });
    await view.rerender({ rows: [A, C] });
    await click("Next");
    expect(onread).toHaveBeenLastCalledWith("PR_B", B);
    expect(onselect).toHaveBeenLastCalledWith("PR_B", B);
  });

  it("moves on from there, and ends after the last PR", async () => {
    let state: SessionState | null = null;
    const ondone = vi.fn(async (_id: string) => true);
    await start({ onread: vi.fn(), ondone, onstate: (s: SessionState | null) => (state = s) });
    expect(state).toMatchObject({ id: "PR_A", at: 1, total: 3, budget: null });
    expect(await state!.next("done")).toBe(true);
    await vi.waitFor(() => expect(state).toMatchObject({ id: "PR_B", at: 2 }));
    await state!.next("skipped");
    await vi.waitFor(() => expect(state).toMatchObject({ id: "PR_C", at: 3 }));
    await state!.next("done");
    await vi.waitFor(() => expect(state).toBeNull());
    expect(ondone.mock.calls).toEqual([["PR_A"], ["PR_C"]]);
    expect(screen.getByTestId("session-completed").textContent).toBe("Completed: 2");
  });

  it("stays on a PR that could not be marked done", async () => {
    let state: SessionState | null = null;
    await start({ ondone: async () => false, onstate: (s: SessionState | null) => (state = s) });
    expect(await state!.next("done")).toBe(false);
    expect(current()).toContain("Alpha");
  });
});
