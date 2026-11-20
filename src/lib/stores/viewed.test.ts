// U11 (#89): "Changed since you last looked": last_viewed_at and
// last_viewed_sha per PR, updated when the detail pane is focused.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import InboxDetail from "../inbox/InboxDetail.svelte";
import { inboxRow } from "../inbox/fixtures";
import { createViewedStore, newCommitsSince, normSha, saveViewed, viewedStore, type ViewedState } from "./viewed";

// #95: the backend command is stubbed; each test sets how it behaves.
const { markPrViewed } = vi.hoisted(() => ({ markPrViewed: vi.fn() }));
vi.mock("../bindings", async (orig) => ({
  ...(await orig<typeof import("../bindings")>()),
  commands: { markPrViewed },
}));

const T0 = Date.UTC(2026, 10, 20, 9, 0);
const A = "a".repeat(40);
const B = "b".repeat(40);
const C = "c".repeat(40);
const D = "d".repeat(40);

// --- #89 clause 1: the store manages last_viewed_at and last_viewed_sha ---
describe("U11 clause 1 (#89): the viewed store keeps last_viewed_at and last_viewed_sha", () => {
  it("markViewed records the time and the head sha", () => {
    const s = createViewedStore({ now: () => T0 });
    expect(s.get("PR_1")).toBeNull();
    expect(s.markViewed("PR_1", A)).toEqual({ last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: A });
    expect(s.get("PR_1")).toEqual({ last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: A });
    expect(s.get("PR_2")).toBeNull();
  });

  it("a later view moves both fields forward", () => {
    let t = T0;
    const s = createViewedStore({ now: () => t });
    s.markViewed("PR_1", A);
    t += 60_000;
    s.markViewed("PR_1", B.toUpperCase());
    expect(s.get("PR_1")).toEqual({ last_viewed_at: "2026-11-20T09:01:00.000Z", last_viewed_sha: B });
  });

  it("an unknown head keeps the sha last seen but still moves last_viewed_at", () => {
    let t = T0;
    const s = createViewedStore({ now: () => t });
    s.markViewed("PR_1", A);
    t += 1000;
    s.markViewed("PR_1", null);
    expect(s.get("PR_1")).toEqual({ last_viewed_at: "2026-11-20T09:00:01.000Z", last_viewed_sha: A });
    s.markViewed("PR_2", "not a sha");
    expect(s.get("PR_2")?.last_viewed_sha).toBeNull();
  });

  it("subscribers see each change; unsubscribe stops them", () => {
    const s = createViewedStore({ now: () => T0 });
    const seen: ViewedState[] = [];
    const off = s.subscribe((v) => seen.push(v));
    s.markViewed("PR_1", A);
    off();
    s.markViewed("PR_2", B);
    expect(seen.map((v) => Object.keys(v))).toEqual([[], ["PR_1"]]);
  });

  it("persist gets each change; a throwing or rejecting persist is ignored", async () => {
    const persist = vi.fn();
    const s = createViewedStore({ now: () => T0, persist });
    s.markViewed("PR_1", A);
    expect(persist).toHaveBeenCalledWith("PR_1", { last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: A });
    const bad = createViewedStore({
      now: () => T0,
      persist: () => {
        throw new Error("db");
      },
    });
    expect(() => bad.markViewed("PR_1", A)).not.toThrow();
    expect(bad.get("PR_1")?.last_viewed_sha).toBe(A);
    const rejecting = createViewedStore({ now: () => T0, persist: () => Promise.reject(new Error("db")) });
    expect(rejecting.markViewed("PR_1", A)).not.toBeNull();
    await new Promise((r) => setTimeout(r, 0));
  });

  it("load takes stored entries and drops invalid ones", () => {
    const s = createViewedStore({
      initial: {
        PR_1: { last_viewed_at: "2026-11-19T10:00:00Z", last_viewed_sha: A },
        PR_2: { last_viewed_at: "garbage", last_viewed_sha: A },
        PR_3: { last_viewed_at: "2026-11-19T10:00:00Z", last_viewed_sha: "<b>" },
        PR_4: null,
      },
    });
    expect(s.get("PR_1")).toEqual({ last_viewed_at: "2026-11-19T10:00:00Z", last_viewed_sha: A });
    expect(s.get("PR_2")).toBeNull();
    expect(s.get("PR_3")).toEqual({ last_viewed_at: "2026-11-19T10:00:00Z", last_viewed_sha: null });
    expect(s.get("PR_4")).toBeNull();
    s.load(null);
    expect(s.get("PR_1")).toBeNull();
  });

  it("hostile ids and clocks never throw and change nothing", () => {
    const s = createViewedStore({
      now: () => {
        throw new Error("clock");
      },
    });
    expect(s.markViewed("PR_1", A)).toBeNull();
    expect(s.get("PR_1")).toBeNull();
    const ok = createViewedStore({ now: () => T0 });
    for (const id of [null, undefined, "", "  ", 3, {}]) expect(ok.markViewed(id, A)).toBeNull();
    expect(ok.get("__proto__")).toBeNull();
    expect(createViewedStore({ now: () => NaN }).markViewed("PR_1", A)).toBeNull();
  });

  it("normSha accepts hex shas only, lower-cased", () => {
    expect(normSha(A.toUpperCase())).toBe(A);
    expect(normSha("abc1234")).toBe("abc1234");
    for (const v of ["abc", "zzzzzzz", null, 7, `${A}\n`]) expect(normSha(v)).toBeNull();
  });
});

// --- #89 clause 2: focusing the detail pane updates the store ---
describe("U11 clause 2 (#89): focusing the PR detail pane marks it viewed", () => {
  it("focus on the pane records last_viewed_at and the row's head sha", async () => {
    const viewed = createViewedStore({ now: () => T0 });
    const row = { ...inboxRow({ node_id: "PR_A" }), head_sha: C };
    render(InboxDetail, { row, viewed });
    expect(viewed.get("PR_A")).toBeNull();
    const pane = screen.getByTestId("detail-slot");
    pane.focus();
    expect(document.activeElement).toBe(pane);
    expect(viewed.get("PR_A")).toEqual({ last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: C });
  });

  it("focus moving into the pane from a child also counts", async () => {
    const viewed = createViewedStore({ now: () => T0 });
    render(InboxDetail, { row: inboxRow({ node_id: "PR_B" }), viewed });
    await fireEvent.focusIn(screen.getByTestId("detail-title"));
    expect(viewed.get("PR_B")?.last_viewed_at).toBe("2026-11-20T09:00:00.000Z");
  });

  it("an empty pane marks nothing", () => {
    const viewed = createViewedStore({ now: () => T0 });
    const seen: ViewedState[] = [];
    viewed.subscribe((v) => seen.push(v));
    render(InboxDetail, { row: null, viewed });
    screen.getByTestId("detail-slot").focus();
    expect(seen).toHaveLength(1);
  });

  it("without a store prop the pane writes to the app's viewed store", () => {
    const row = { ...inboxRow({ node_id: "PR_DEFAULT_89" }), head_sha: D };
    render(InboxDetail, { row });
    screen.getByTestId("detail-slot").focus();
    expect(viewedStore.get("PR_DEFAULT_89")?.last_viewed_sha).toBe(D);
  });
});

// --- #89 clause 3: new commits count against last_viewed_sha ---
describe("U11 clause 3 (#89): new commits are counted from last_viewed_sha", () => {
  const commits = [A, B, C, D];

  it.each([
    ["viewed at the first commit", A, 3],
    ["viewed in the middle", B, 2],
    ["viewed at the head", D, 0],
    ["case-insensitive", C.toUpperCase(), 1],
  ] as const)("%s", (_n, sha, want) => {
    expect(newCommitsSince(commits, sha)).toBe(want);
  });

  it("never viewed, or a sha no longer in the history, gives no count", () => {
    expect(newCommitsSince(commits, null)).toBeNull();
    expect(newCommitsSince(commits, "e".repeat(40))).toBeNull();
    expect(newCommitsSince(null, A)).toBeNull();
    expect(newCommitsSince([], A)).toBeNull();
  });

  it("junk entries in the commit list are not counted", () => {
    expect(newCommitsSince([A, "junk", null, B], A)).toBe(1);
  });

  it("end to end: view at one head, two commits land, the count is 2; viewing again resets it", () => {
    const viewed = createViewedStore({ now: () => T0 });
    viewed.markViewed("PR_1", B);
    const after = [A, B, C, D];
    expect(newCommitsSince(after, viewed.get("PR_1")?.last_viewed_sha)).toBe(2);
    viewed.markViewed("PR_1", D);
    expect(newCommitsSince(after, viewed.get("PR_1")?.last_viewed_sha)).toBe(0);
  });
});

// --- #95: viewed state is saved through the mark_pr_viewed command ---
describe("U11 (#95): viewed state persists through mark_pr_viewed", () => {
  it("clause 1: saveViewed calls the command with the PR id and head sha", async () => {
    markPrViewed.mockReset().mockResolvedValue(null);
    await saveViewed("PR_1", { last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: A });
    expect(markPrViewed).toHaveBeenCalledWith("PR_1", A);
  });

  it("clause 1: a view with no known sha is not sent", async () => {
    markPrViewed.mockReset().mockResolvedValue(null);
    await saveViewed("PR_1", { last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: null });
    expect(markPrViewed).not.toHaveBeenCalled();
  });

  it("clause 1: focusing the pane on the app store calls the command", () => {
    markPrViewed.mockReset().mockResolvedValue(null);
    render(InboxDetail, { row: inboxRow({ node_id: "PR_CMD_95", head_sha: B }) });
    screen.getByTestId("detail-slot").focus();
    expect(markPrViewed).toHaveBeenCalledWith("PR_CMD_95", B);
  });

  it("clause 2: the pane reads head_sha and last_viewed_sha from the row", () => {
    render(InboxDetail, { row: inboxRow({ node_id: "PR_ROW_95", head_sha: D, last_viewed_sha: B }) });
    const pane = screen.getByTestId("detail-slot");
    expect(pane.dataset.headSha).toBe(D);
    expect(newCommitsSince([A, B, C, D], pane.dataset.lastViewedSha)).toBe(2);
  });

  it("clause 2: focusing marks the row's typed head_sha without a cast", () => {
    const viewed = createViewedStore({ now: () => T0 });
    render(InboxDetail, { row: inboxRow({ node_id: "PR_TYPED_95", head_sha: C }), viewed });
    screen.getByTestId("detail-slot").focus();
    expect(viewed.get("PR_TYPED_95")?.last_viewed_sha).toBe(C);
  });

  it("clause 3: a rejecting or throwing save leaves the pane usable and state intact", async () => {
    for (const fail of [
      () => markPrViewed.mockReset().mockRejectedValue(new Error("db down")),
      () =>
        markPrViewed.mockReset().mockImplementation(() => {
          throw new Error("no backend");
        }),
    ]) {
      fail();
      await expect(saveViewed("PR_1", { last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: A })).resolves.toBeUndefined();
      const viewed = createViewedStore({ now: () => T0, persist: saveViewed });
      const { unmount } = render(InboxDetail, { row: inboxRow({ node_id: "PR_FAIL_95", head_sha: A }), viewed });
      const pane = screen.getByTestId("detail-slot");
      pane.focus();
      await new Promise((r) => setTimeout(r, 0));
      expect(viewed.get("PR_FAIL_95")).toEqual({ last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: A });
      expect(screen.getByTestId("detail-title").textContent).toBe("PR 1");
      pane.blur();
      pane.focus();
      expect(document.activeElement).toBe(pane);
      unmount();
    }
  });
});
