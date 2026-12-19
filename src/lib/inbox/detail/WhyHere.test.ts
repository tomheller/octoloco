// "Why is this here?": the detail pane explains the row's reason, your role,
// every other reason that matched, and the local facts behind its place.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { createViewedStore } from "../../stores/viewed";
import InboxDetail from "../InboxDetail.svelte";
import { inboxRow, prDetail } from "../fixtures";
import { whyHere } from "../viewModel";

const ROW = { bucket: "NEEDS_ME", reason: "REVIEW_REQUESTED", my_role: "REVIEWER", pinned: false, is_stale: false };

describe("whyHere", () => {
  it("names the list, the reason and the role", () => {
    const w = whyHere(ROW, ["REVIEW_REQUESTED"]);
    expect(w.headline).toBe("It is in Needs me because of “Review requested”.");
    expect(w.role).toContain("reviewer");
    expect(w.also).toEqual([]);
    expect(w.notes).toEqual([]);
  });

  it("lists the other matches in order, never repeating the primary or a duplicate", () => {
    const w = whyHere(ROW, ["REVIEW_REQUESTED", "CI_FAILING", "CI_FAILING", "UNRESOLVED_THREADS"]);
    expect(w.also.map((c) => c.code)).toEqual(["CI_FAILING", "UNRESOLVED_THREADS"]);
  });

  it("says Waiting for a waiting row and falls back for an unknown role", () => {
    const w = whyHere({ ...ROW, bucket: "WAITING", reason: "AWAITING_REVIEWERS", my_role: "???" }, []);
    expect(w.headline).toContain("Waiting");
    expect(w.role).toContain("neither");
  });

  it("notes a pinned and a stale row", () => {
    expect(whyHere({ ...ROW, pinned: true, is_stale: true }, []).notes).toHaveLength(2);
  });

  it("never throws on an unknown code", () => {
    expect(() => whyHere(ROW, ["NOPE"])).not.toThrow();
    expect(whyHere(ROW, ["NOPE"]).also[0].known).toBe(false);
  });
});

async function pane(reasons: string[], row = inboxRow({ node_id: "PR_D", reason: "REVIEW_REQUESTED", my_role: "REVIEWER" })) {
  const load = vi.fn(async () => ({ ok: prDetail({ reasons }) }));
  render(InboxDetail, { row, viewed: createViewedStore({ now: () => 0 }), load });
  await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
}

describe("the Why is this here? disclosure", () => {
  it("opens to the headline, the role and the other reasons that matched", async () => {
    await pane(["REVIEW_REQUESTED", "CI_FAILING"]);
    const box = screen.getByTestId("why-here");
    await fireEvent.click(within(box).getByTestId("why-here-toggle"));
    expect(within(box).getByTestId("why-here-headline").textContent).toContain("Review requested");
    expect(within(box).getByTestId("why-here-role").textContent).toContain("reviewer");
    const also = within(box).getByTestId("why-here-also");
    expect(within(also).getAllByRole("listitem").map((li) => li.dataset.reason)).toEqual(["CI_FAILING"]);
  });

  it("has no Also true list when only the primary reason matched", async () => {
    await pane(["REVIEW_REQUESTED"]);
    expect(screen.queryByTestId("why-here-also")).toBeNull();
  });

  it("is not offered before the detail has loaded", () => {
    const load = vi.fn(() => new Promise<never>(() => {}));
    render(InboxDetail, { row: inboxRow({ node_id: "PR_D" }), viewed: createViewedStore({ now: () => 0 }), load });
    expect(screen.queryByTestId("why-here")).toBeNull();
  });
});
