// U38: each Needs-me row shows its one-line reason explanation beside the chip.
import { render, screen, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { mockApi } from "../shell/mockApi";
import { inboxRow } from "./fixtures";
import Inbox from "./Inbox.svelte";
import { createInboxScreen } from "./screen";
import { REASONS, type ReasonCode } from "./viewModel";

const NOW = Date.parse("2026-11-18T13:00:00Z");
const SHOWN: ReasonCode[] = ["REVIEW_REQUESTED", "RE_REVIEW_REQUESTED", "NEW_COMMITS_SINCE_MY_REVIEW", "MENTIONED", "CHANGES_REQUESTED", "CI_FAILING"];

async function renderRows(bucket: "NEEDS_ME" | "WAITING") {
  const rows = SHOWN.map((reason, i) => inboxRow({ node_id: `PR_${i}`, number: i + 1, title: `PR ${i}`, reason, bucket }));
  const api = mockApi();
  const key = bucket === "NEEDS_ME" ? "NeedsMe" : "Waiting";
  api.inbox = { rows: { [key]: rows }, tally: { needs_me: bucket === "NEEDS_ME" ? rows.length : 0, pinned: 0, waiting: bucket === "WAITING" ? rows.length : 0, done: 0, snoozed: 0 } };
  const store = createInboxScreen(api);
  await store.refresh();
  render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 900 });
  return rows;
}

describe("U38: reason explanation beside the chip", () => {
  it("clause 1: every Needs-me row shows its reason's one-line explanation", async () => {
    const rows = await renderRows("NEEDS_ME");
    const shown = screen.getAllByTestId("inbox-row");
    expect(shown).toHaveLength(rows.length);
    shown.forEach((el, i) => {
      const reason = within(el).getByTestId("reason-chip").dataset.reason as ReasonCode;
      expect(within(el).getByTestId("reason-explanation").textContent).toBe(REASONS[reason].explanation);
      expect(REASONS[reason].explanation).not.toMatch(/\n/);
      expect(reason).toBe(SHOWN[i]);
    });
  });

  it("clause 2: the explanation text contains no reason code", async () => {
    await renderRows("NEEDS_ME");
    for (const el of screen.getAllByTestId("reason-explanation")) {
      for (const code of Object.keys(REASONS)) expect(el.textContent ?? "").not.toContain(code);
      expect(el.textContent ?? "").not.toMatch(/[A-Z]{2,}_[A-Z_]+/);
    }
    for (const spec of Object.values(REASONS)) expect(spec.explanation).not.toMatch(/[A-Z]{2,}_[A-Z_]+/);
  });

  it("only Needs-me rows carry the explanation line", async () => {
    await renderRows("WAITING");
    expect(screen.queryAllByTestId("reason-explanation")).toHaveLength(0);
  });
});

describe("U37: new events since last viewed", () => {
  async function renderWith(n: number | null | undefined) {
    const row = inboxRow({ node_id: "PR_N", title: "Has events", new_events_since_viewed: n });
    const api = mockApi();
    api.inbox = { rows: { NeedsMe: [row] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    const store = createInboxScreen(api);
    await store.refresh();
    render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 900 });
    return screen.getByTestId("inbox-row");
  }

  it("clause 1: new_events_since_viewed 3 shows the text '3 new'", async () => {
    const el = await renderWith(3);
    expect(within(el).getByTestId("row-new-events").textContent).toBe("3 new");
  });

  it("clause 2: new_events_since_viewed null shows no count", async () => {
    const el = await renderWith(null);
    expect(within(el).queryByTestId("row-new-events")).toBeNull();
    expect(el.textContent ?? "").not.toMatch(/\bnew\b/i);
  });

  it("clause 3: new_events_since_viewed 0 shows no count", async () => {
    const el = await renderWith(0);
    expect(within(el).queryByTestId("row-new-events")).toBeNull();
  });
});

describe("estLabel", () => {
  it("shows whole minutes, and hours past an hour", async () => {
    const { estLabel } = await import("./rowMeta");
    expect(estLabel(13)).toBe("~13 min");
    expect(estLabel(6.5)).toBe("~7 min");
    expect(estLabel(0.5)).toBe("~1 min");
    expect(estLabel(60)).toBe("~1 h");
    expect(estLabel(90)).toBe("~1.5 h");
  });
  it("is null when there is no estimate or it is not a positive number", async () => {
    const { estLabel } = await import("./rowMeta");
    for (const v of [null, undefined, 0, -3, Number.NaN, Number.POSITIVE_INFINITY]) expect(estLabel(v)).toBeNull();
  });
});

describe("the review estimate on a row", () => {
  it("shows beside the age for review work and not otherwise", async () => {
    const rows = [inboxRow({ node_id: "PR_a", number: 1, reason: "REVIEW_REQUESTED", est_min: 13 }), inboxRow({ node_id: "PR_b", number: 2, reason: "CI_FAILING", est_min: null })];
    const api = mockApi();
    api.inbox = { rows: { NeedsMe: rows }, tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    const store = createInboxScreen(api);
    await store.refresh();
    render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 900 });
    const ests = await screen.findAllByTestId("row-est");
    expect(ests).toHaveLength(1);
    expect(ests[0].textContent).toBe("~13 min");
  });
});

describe("the review estimate in the detail facts", () => {
  it("shows Review time when the row has an estimate", async () => {
    const Overview = (await import("./detail/Overview.svelte")).default;
    const { prSummary } = await import("./fixtures");
    const withEst = render(Overview, { props: { row: inboxRow({ est_min: 26 }), summary: prSummary(), part: "facts" } });
    expect(screen.getByTestId("detail-est").textContent).toBe("~26 min");
    withEst.unmount();
    render(Overview, { props: { row: inboxRow({ est_min: null }), summary: prSummary(), part: "facts" } });
    expect(screen.queryByTestId("detail-est")).toBeNull();
  });
});
