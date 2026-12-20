// U46, U49: the plan screen of the review session: budget, the planned PRs
// with estimates and reasons, remove / add, re-plan, and start.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { LeftOut, PlannedPr, SessionPlan } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { inboxRow } from "./fixtures";
import ReviewSession from "./ReviewSession.svelte";

const A = inboxRow({ node_id: "PR_A", number: 1, title: "Alpha" });
const B = inboxRow({ node_id: "PR_B", number: 2, title: "Beta" });
const C = inboxRow({ node_id: "PR_C", number: 3, title: "Gamma" });

function item(r: { node_id: string; number: number; title: string }, est: number, why: string[] = ["about 8 min for ~200 lines"]): PlannedPr {
  return { pr_id: r.node_id, repo_full_name: "acme/api", number: r.number, title: r.title, reason: "REVIEW_REQUESTED", est_min: est, base_min: est, value: 100, why };
}
function left(r: { node_id: string; number: number; title: string }, est: number, cause: LeftOut["cause"]): LeftOut {
  return { pr_id: r.node_id, repo_full_name: "acme/api", number: r.number, title: r.title, reason: "REVIEW_REQUESTED", est_min: est, base_min: est, value: 50, cause };
}
function plan(budget: number, items: PlannedPr[], leftOut: LeftOut[] = [], speed = 1): SessionPlan {
  return { budget_min: budget, speed, planned_min: 0, items, left_out: leftOut };
}

async function open(impl: (b: number, o: string) => SessionPlan | "fail" = (b) => plan(b, [item(A, 8), item(B, 5)], [left(C, 40, "TooBig")])) {
  const api = mockApi();
  api.planReviewSessionImpl = async (b, o) => {
    const r = impl(b, o);
    return r === "fail" ? { error: "Database" } : { ok: r };
  };
  const onselect = vi.fn();
  render(ReviewSession, { props: { rows: [A, B, C], onselect, api } });
  await waitFor(() => expect(screen.queryByText("Planning…")).toBeNull());
  return { api, onselect };
}
const click = (n: string | RegExp) => fireEvent.click(screen.getByRole("button", { name: n }));

describe("the plan screen", () => {
  it("without a planner the session opens on the checklist, with no way to the plan", () => {
    render(ReviewSession, { props: { rows: [A] } });
    expect(screen.getByTestId("session-picked")).toBeTruthy();
    expect(screen.queryByTestId("session-fit")).toBeNull();
  });

  it("opens on the plan screen by default and plans straight away", async () => {
    const { api } = await open();
    expect(screen.getByRole("heading", { name: "Plan a session" })).toBeTruthy();
    expect(screen.queryByTestId("session-picked")).toBeNull();
    expect(api.planReviewSessionCalls).toHaveLength(1);
  });

  it("with nothing to review it shows the empty checklist, not a plan", () => {
    render(ReviewSession, { props: { rows: [], api: mockApi() } });
    expect(screen.getByTestId("session-empty")).toBeTruthy();
  });

  it("Plan by time returns from the checklist to the plan", async () => {
    await open();
    await click("Pick myself");
    await fireEvent.click(screen.getByTestId("session-fit"));
    await waitFor(() => expect(screen.getAllByTestId("plan-item").length).toBeGreaterThan(0));
  });

  it("plans 30 minutes first and lists each PR with its estimate and reasons", async () => {
    const { api } = await open();
    expect(api.planReviewSessionCalls).toEqual([[30, "Value"]]);
    const rows = screen.getAllByTestId("plan-item");
    expect(rows.map((r) => r.getAttribute("data-id"))).toEqual(["PR_A", "PR_B"]);
    expect(within(rows[0]).getByText("~8 min")).toBeTruthy();
    expect(within(rows[0]).getByText("about 8 min for ~200 lines")).toBeTruthy();
    expect(screen.getByRole("button", { name: "30 min", pressed: true })).toBeTruthy();
  });

  it("shows the total against the budget, overhead included", async () => {
    await open();
    // 8 + 5 + 2 minutes of switching.
    expect(screen.getByTestId("plan-total").textContent).toMatch(/2 PRs · about 15 of 30 min/);
  });

  it("reports a PR that is longer than the whole budget with its estimate", async () => {
    await open();
    const l = screen.getByTestId("plan-left-item");
    expect(l.getAttribute("data-cause")).toBe("TooBig");
    expect(within(l).getByText("~40 min")).toBeTruthy();
    expect(within(l).getByText("Longer than your whole budget")).toBeTruthy();
  });

  it("choosing another budget plans again", async () => {
    const { api } = await open();
    await click("60 min");
    await waitFor(() => expect(api.planReviewSessionCalls.at(-1)).toEqual([60, "Value"]));
    expect(screen.getByRole("button", { name: "60 min", pressed: true })).toBeTruthy();
  });

  it("a custom number of minutes plans, clamped to a day's work", async () => {
    const { api } = await open();
    const box = screen.getByTestId("session-custom") as HTMLInputElement;
    await fireEvent.input(box, { target: { value: "45" } });
    await fireEvent.change(box);
    await waitFor(() => expect(api.planReviewSessionCalls.at(-1)?.[0]).toBe(45));
    await fireEvent.input(box, { target: { value: "9999" } });
    await fireEvent.change(box);
    await waitFor(() => expect(api.planReviewSessionCalls.at(-1)?.[0]).toBe(480));
  });

  it("ignores a custom value that is too small or not a number", async () => {
    const { api } = await open();
    const n = api.planReviewSessionCalls.length;
    const box = screen.getByTestId("session-custom") as HTMLInputElement;
    await fireEvent.input(box, { target: { value: "2" } });
    await fireEvent.change(box);
    expect(api.planReviewSessionCalls.length).toBe(n);
  });

  it("changing the order plans again with it", async () => {
    const { api } = await open();
    await fireEvent.change(screen.getByLabelText("Order"), { target: { value: "QuickWins" } });
    await waitFor(() => expect(api.planReviewSessionCalls.at(-1)).toEqual([30, "QuickWins"]));
  });

  it("removing a PR moves it to the left-out list and the total follows", async () => {
    await open();
    await click(/Remove #2/);
    expect(screen.getAllByTestId("plan-item")).toHaveLength(1);
    expect(screen.getByTestId("plan-total").textContent).toMatch(/1 PR · about 9 of 30 min/);
    expect(screen.getAllByTestId("plan-left-item").map((e) => e.getAttribute("data-id"))).toContain("PR_B");
  });

  it("adding a left-out PR beyond the budget says how far over", async () => {
    await open();
    await click(/Add #3/);
    expect(screen.getAllByTestId("plan-item")).toHaveLength(3);
    // 8 + 5 + 40 + 3 = 56 of 30.
    expect(screen.getByTestId("plan-total").textContent).toMatch(/about 56 of 30 min, 26 over/);
    expect(screen.queryByTestId("plan-left-out")).toBeNull();
  });

  it("mentions your pace only when it differs from the average", async () => {
    await open((b) => plan(b, [item(A, 8)], [], 1.5));
    expect(screen.getByTestId("plan-pace").textContent).toContain("1.5×");
  });

  it("says so when nothing fits and when there is nothing to review", async () => {
    await open((b) => plan(b, [], [left(A, 40, "TooBig")]));
    expect(screen.getByTestId("plan-empty").textContent).toMatch(/Nothing fits/);
    expect((screen.getByRole("button", { name: "Start session" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("says so when the planner is empty", async () => {
    await open((b) => plan(b, []));
    expect(screen.getByTestId("plan-empty").textContent).toMatch(/Nothing to review/);
  });

  it("a failed plan shows a retry, never raw text", async () => {
    await open(() => "fail");
    expect(screen.getByTestId("plan-error").textContent).toContain("Couldn't plan a session");
    expect(screen.getByTestId("plan-error").textContent).not.toContain("Database");
  });

  it("starting runs the planned PRs, in plan order, with their estimates", async () => {
    const { onselect } = await open();
    await click(/Remove #2/);
    await click("Start session");
    expect(screen.getByTestId("session-position").textContent).toBe("1 of 1");
    expect(screen.getByTestId("session-current").textContent).toContain("Alpha");
    expect(screen.getByTestId("session-est").textContent).toBe("~8 min");
    expect(onselect.mock.calls.map((c) => c[0])).toEqual(["PR_A"]);
  });

  it("Pick myself goes back to the checklist", async () => {
    await open();
    await click("Pick myself");
    expect(screen.getByTestId("session-picked")).toBeTruthy();
  });

  it("a slow plan that answers late does not overwrite a newer one", async () => {
    const api = mockApi();
    const resolvers: Array<(p: SessionPlan) => void> = [];
    api.planReviewSessionImpl = (b) => new Promise((res) => resolvers.push((p) => res({ ok: p })));
    render(ReviewSession, { props: { rows: [A, B], api } });
    await click("60 min");
    resolvers[1](plan(60, [item(B, 5)]));
    await waitFor(() => expect(screen.getAllByTestId("plan-item")).toHaveLength(1));
    resolvers[0](plan(30, [item(A, 8), item(C, 9)]));
    await Promise.resolve();
    expect(screen.getAllByTestId("plan-item").map((e) => e.getAttribute("data-id"))).toEqual(["PR_B"]);
  });
});
