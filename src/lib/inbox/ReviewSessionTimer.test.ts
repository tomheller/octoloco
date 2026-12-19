// U50, D10: the session timer, the soft time-up nudge, minutes per PR in the
// summary, and saving a planned session to the local history.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PlannedPr } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { inboxRow } from "./fixtures";
import ReviewSession from "./ReviewSession.svelte";

const A = inboxRow({ node_id: "PR_A", number: 1, title: "Alpha", reason: "REVIEW_REQUESTED" });
const B = inboxRow({ node_id: "PR_B", number: 2, title: "Beta", reason: "RE_REVIEW_REQUESTED" });
const C = inboxRow({ node_id: "PR_C", number: 3, title: "Gamma" });

const planned = (r: { node_id: string; number: number; title: string; reason: string }, est: number, base: number): PlannedPr => ({
  pr_id: r.node_id, repo_full_name: "acme/api", number: r.number, title: r.title, reason: r.reason, est_min: est, base_min: base, value: 90, why: ["x"],
});

let now = 0;
const clock = () => now;
/** Moves the clock and lets the one-second tick run. */
async function advance(seconds: number) {
  now += seconds * 1000;
  await vi.advanceTimersByTimeAsync(1000);
}

beforeEach(() => {
  vi.useFakeTimers();
  now = 1_000_000;
});
afterEach(() => vi.useRealTimers());

const click = (n: string) => fireEvent.click(screen.getByRole("button", { name: n }));

async function startPlanned(minutes = 30) {
  const api = mockApi();
  api.planReviewSessionImpl = async (b) => ({ ok: { budget_min: b, speed: 1, planned_min: 20, items: [planned(A, 12, 10), planned(B, 6, 5)], left_out: [] } });
  render(ReviewSession, { props: { rows: [A, B, C], api, clock } });
  await fireEvent.click(screen.getByTestId("session-fit"));
  await waitFor(() => expect(screen.getAllByTestId("plan-item")).toHaveLength(2));
  if (minutes !== 30) await click(`${minutes} min`);
  await waitFor(() => expect(screen.getAllByTestId("plan-item")).toHaveLength(2));
  await click("Start session");
  return api;
}

describe("the session clock", () => {
  it("counts up against the budget on a planned session", async () => {
    await startPlanned();
    expect(screen.getByTestId("session-timer").textContent).toMatch(/0:00\s*of 30:00/);
    await advance(125);
    expect(screen.getByTestId("session-timer").textContent).toMatch(/2:05\s*of 30:00/);
  });

  it("a hand-picked session shows elapsed time with no budget and no nudge", async () => {
    render(ReviewSession, { props: { rows: [A, B], clock } });
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await click("Start session");
    await advance(4000);
    expect(screen.getByTestId("session-timer").textContent).not.toContain(" of ");
    expect(screen.queryByTestId("session-timeup")).toBeNull();
  });

  it("pausing stops the clock and resuming restarts it", async () => {
    await startPlanned();
    await advance(60);
    await click("Pause");
    expect(screen.getByTestId("session-timer").getAttribute("data-paused")).toBe("true");
    await advance(600);
    expect(screen.getByTestId("session-timer").textContent).toMatch(/1:00/);
    await click("Resume");
    await advance(30);
    expect(screen.getByTestId("session-timer").textContent).toMatch(/1:3\d/);
  });

  it("moving to another PR resumes a paused clock", async () => {
    await startPlanned();
    await click("Pause");
    await click("Next");
    expect(screen.getByTestId("session-timer").getAttribute("data-paused")).toBe("false");
  });
});

describe("the time-up nudge", () => {
  it("appears when the budget is used up, and the session carries on", async () => {
    await startPlanned(15);
    expect(screen.queryByTestId("session-timeup")).toBeNull();
    await advance(15 * 60);
    expect(screen.getByTestId("session-timeup").textContent).toContain("Time's up");
    // Nothing ended: the PR is still there and can be marked.
    expect(screen.getByTestId("session-current").textContent).toContain("Alpha");
    await click("Done");
    expect(screen.getByTestId("session-current").textContent).toContain("Beta");
  });

  it("Keep going dismisses it and it does not come back", async () => {
    await startPlanned(15);
    await advance(15 * 60);
    await click("Keep going");
    expect(screen.queryByTestId("session-timeup")).toBeNull();
    await advance(60);
    expect(screen.queryByTestId("session-timeup")).toBeNull();
  });

  it("End session from the nudge shows the summary", async () => {
    await startPlanned(15);
    await advance(15 * 60);
    const nudge = screen.getByTestId("session-timeup");
    await fireEvent.click(nudge.querySelectorAll("button")[1]);
    expect(screen.getByText("Session summary")).toBeTruthy();
  });
});

describe("the summary", () => {
  it("lists the minutes spent on each PR against its estimate", async () => {
    await startPlanned();
    await advance(8 * 60);
    await click("Done");
    await advance(2 * 60);
    await click("Skip");
    await click("End session");
    const rows = screen.getAllByTestId("session-spent");
    expect(rows.map((r) => r.getAttribute("data-mark"))).toEqual(["done", "skipped"]);
    expect(rows[0].textContent).toContain("8 min");
    expect(rows[0].textContent).toContain("estimated ~12 min");
    expect(rows[1].textContent).toContain("2 min");
    expect(screen.getByTestId("session-total").textContent).toContain("Time: 10 min of 30 min");
  });

  it("marks a PR that was never reached", async () => {
    await startPlanned();
    await advance(60);
    await click("Done");
    await click("End session");
    const rows = screen.getAllByTestId("session-spent");
    expect(rows[1].getAttribute("data-mark")).toBe("none");
    expect(rows[1].textContent).toContain("Not reached");
  });

  it("time while paused is not counted", async () => {
    await startPlanned();
    await advance(60);
    await click("Pause");
    await advance(3600);
    await click("Resume");
    await click("Done");
    await click("End session");
    expect(screen.getAllByTestId("session-spent")[0].textContent).toContain("1 min");
  });
});

describe("saving to history", () => {
  it("records the marked PRs with the unscaled estimate and the minutes spent", async () => {
    const api = await startPlanned();
    await advance(9 * 60);
    await click("Done");
    await advance(3 * 60);
    await click("Skip");
    await click("End session");
    await vi.advanceTimersByTimeAsync(0);
    expect(api.recordReviewSessionCalls).toHaveLength(1);
    const [id, results] = api.recordReviewSessionCalls[0];
    expect(id.length).toBeGreaterThan(0);
    expect(results.map((r) => [r.pr_id, r.est_min, Math.round(r.actual_min ?? 0), r.done])).toEqual([
      ["PR_A", 10, 9, true],
      ["PR_B", 5, 3, false],
    ]);
    expect(screen.getByTestId("session-saved")).toBeTruthy();
  });

  it("leaves out PRs that were never reached, and saves nothing when none were", async () => {
    const api = await startPlanned();
    await advance(60);
    await click("End session");
    await vi.advanceTimersByTimeAsync(0);
    expect(api.recordReviewSessionCalls).toEqual([]);
  });

  it("a hand-picked session is not saved: it has no estimate to calibrate", async () => {
    const api = mockApi();
    render(ReviewSession, { props: { rows: [A], api, clock } });
    await fireEvent.click(screen.getByLabelText(/Alpha/));
    await click("Start session");
    await advance(60);
    await click("Done");
    await click("End session");
    expect(api.recordReviewSessionCalls).toEqual([]);
  });

  it("says so, without raw text, when saving fails", async () => {
    const api = await startPlanned();
    api.recordReviewSession = async () => ({ error: "Database" });
    await advance(60);
    await click("Done");
    await click("End session");
    await vi.advanceTimersByTimeAsync(0);
    expect(screen.getByTestId("session-save-failed").textContent).not.toContain("Database");
  });

  it("a new session starts with a clean clock", async () => {
    await startPlanned();
    await advance(100);
    await click("End session");
    await click("New session");
    expect(screen.getByTestId("session-picked")).toBeTruthy();
  });
});
