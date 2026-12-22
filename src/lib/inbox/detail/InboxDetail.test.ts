// U9 part 2 (#117): the detail pane shows Overview and Activity timeline
// from get_pr_detail, still marks viewed on focus, and survives NotFound.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import App from "../../../App.svelte";
import { mockApi } from "../../shell/mockApi";
import { describe, expect, it, vi } from "vitest";
import type { Result } from "../../api";
import type { DetailError, Event_Serialize, PrDetailView_Serialize, Review_Serialize } from "../../bindings";
import { createViewedStore } from "../../stores/viewed";
import InboxDetail from "../InboxDetail.svelte";
import { inboxRow, prDetail } from "../fixtures";
import { timelineEntries } from "./timeline";

const T0 = Date.UTC(2026, 10, 20, 9, 0);
const HEAD = "c".repeat(40);

function ev(id: string, kind: string, at: string, actor: string | null = "alice", bot = false): Event_Serialize {
  return { id, kind, actor_login: actor, actor_is_bot: bot, occurred_at: at, head_sha: null, payload: null };
}
function rv(id: string, state: string, at: string | null, author = "bob"): Review_Serialize {
  return { id, author_login: author, state, commit_sha: null, submitted_at: at };
}

function detail(over: Partial<PrDetailView_Serialize> = {}): PrDetailView_Serialize {
  return prDetail({
    reviews: [rv("R1", "CHANGES_REQUESTED", "2026-11-18T12:00:00Z"), rv("R2", "PENDING", null)],
    events: [
      ev("E3", "MERGED", "2026-11-19T09:00:00Z"),
      ev("E1", "REVIEW_REQUESTED", "2026-11-18T09:00:00Z"),
      ev("E2", "FORCE_PUSHED", "2026-11-18T15:00:00Z", "ci-bot", true),
    ],
    ...over,
  });
}

const row = () => inboxRow({ node_id: "PR_D", title: "Row title", number: 42, head_sha: HEAD });

async function loaded(load: (id: string) => Promise<Result<PrDetailView_Serialize, DetailError>> = vi.fn(async () => ({ ok: detail() }))) {
  const viewed = createViewedStore({ now: () => T0 });
  const r = render(InboxDetail, { row: row(), viewed, load });
  const slot = screen.getByTestId("detail-slot");
  await waitFor(() => expect(slot.dataset.detail).toBe("loaded"));
  return { ...r, slot, viewed, load };
}

// --- clause 1: Overview from get_pr_detail ---
describe("U9 clause 1 (#117): Overview renders the stored summary", () => {
  it("asks get_pr_detail for the selected PR's id", async () => {
    const { load } = await loaded();
    expect(load).toHaveBeenCalledWith("PR_D");
  });

  it("shows title, author, branches, state, labels and description from the summary", async () => {
    await loaded();
    expect(screen.getByTestId("detail-title").textContent).toBe("Stored title from detail");
    expect(screen.getByTestId("detail-author").textContent).toBe("carol");
    expect(screen.getByTestId("detail-branches").textContent).toBe("fix/login → main");
    expect(screen.getByTestId("detail-state").textContent).toBe("Open");
    const labels = within(screen.getByTestId("detail-labels")).getAllByRole("listitem");
    expect(labels.map((l) => l.textContent)).toEqual(["bug", "security"]);
    expect(screen.getByTestId("detail-body").textContent).toBe("Fixes the login loop.\nSecond line.");
    expect(within(screen.getByTestId("detail-section-overview")).getByRole("heading").textContent).toBe("Overview");
  });

  it.each([
    [{ state: "OPEN", is_draft: true }, "Draft"],
    [{ state: "MERGED", is_draft: false }, "Merged"],
    [{ state: "CLOSED", is_draft: false }, "Closed"],
  ] as const)("state %o reads %s", async (s, want) => {
    const d = detail();
    await loaded(async () => ({ ok: { ...d, summary: { ...d.summary, ...s } } }));
    expect(screen.getByTestId("detail-state").textContent).toBe(want);
  });

  it("no labels and no body say so instead of showing nothing", async () => {
    const d = detail();
    await loaded(async () => ({ ok: { ...d, summary: { ...d.summary, labels: [], body: null } } }));
    expect(screen.queryByTestId("detail-labels")).toBeNull();
    expect(screen.getByTestId("detail-labels-none").textContent).toBe("None");
    expect(screen.getByTestId("detail-body-none")).toBeTruthy();
  });
});

// --- clause 2: Activity timeline ---
describe("U9 clause 2 (#117): the Activity timeline lists events and reviews in time order", () => {
  it("one timeline item per stored event and submitted review, newest first", async () => {
    await loaded();
    const items = within(screen.getByTestId("detail-timeline")).getAllByTestId("timeline-item");
    expect(items.map((i) => i.dataset.key)).toEqual(["event:E3", "event:E2", "review:R1", "event:E1"]);
    expect(items[3].textContent).toContain("review requested");
    expect(items[2].textContent).toContain("reviewed: changes requested");
    expect(items[2].querySelector("time")?.getAttribute("datetime")).toBe("2026-11-18T12:00:00Z");
  });

  it("bot events are marked compact with a BOT tag; human ones are not", async () => {
    await loaded();
    const items = screen.getAllByTestId("timeline-item");
    const bot = items.find((i) => i.dataset.key === "event:E2")!;
    expect(bot.classList.contains("bot")).toBe(true);
    expect(bot.textContent).toContain("BOT");
    expect(items.find((i) => i.dataset.key === "event:E1")!.textContent).not.toContain("BOT");
  });

  it("no events and no submitted reviews shows an empty note", async () => {
    await loaded(async () => ({ ok: detail({ events: [], reviews: [rv("R9", "PENDING", null)] }) }));
    expect(screen.queryAllByTestId("timeline-item")).toHaveLength(0);
    expect(screen.getByTestId("detail-timeline-empty")).toBeTruthy();
  });

  it("timelineEntries: ties keep events first, unparsable times are dropped", () => {
    const at = "2026-11-18T10:00:00Z";
    const got = timelineEntries([ev("E1", "COMMENTED", at), ev("EX", "MERGED", "garbage")], [rv("R1", "APPROVED", at)]);
    expect(got.map((e) => e.key)).toEqual(["event:E1", "review:R1"]);
  });
});

// --- clause 3: viewed on focus; NotFound still renders ---
describe("U9 clause 3 (#117): focus still marks viewed; NotFound still renders", () => {
  it("focusing the loaded pane marks the PR viewed with the row's head sha", async () => {
    const { slot, viewed } = await loaded();
    slot.focus();
    expect(viewed.get("PR_D")).toEqual({ last_viewed_at: "2026-11-20T09:00:00.000Z", last_viewed_sha: HEAD });
    expect(slot.dataset.headSha).toBe(HEAD);
  });

  it("a NotFound answer keeps the row's header, says so, and focus still marks viewed", async () => {
    const viewed = createViewedStore({ now: () => T0 });
    render(InboxDetail, { row: row(), viewed, load: async () => ({ error: "NotFound" as const }) });
    const slot = screen.getByTestId("detail-slot");
    await waitFor(() => expect(slot.dataset.detail).toBe("failed"));
    expect(screen.getByTestId("detail-error").dataset.code).toBe("NotFound");
    expect(screen.getByTestId("detail-title").textContent).toBe("Row title");
    expect(screen.queryByTestId("detail-section-overview")).toBeNull();
    expect(screen.queryByTestId("detail-timeline")).toBeNull();
    slot.focus();
    expect(viewed.get("PR_D")?.last_viewed_sha).toBe(HEAD);
  });

  it("a throwing loader or a database error also leaves the pane usable", async () => {
    for (const [load, code] of [
      [async () => ({ error: "Database" as const }), "Database"],
      [
        () => {
          throw new Error("no backend");
        },
        "Unknown",
      ],
    ] as const) {
      const { unmount } = render(InboxDetail, { row: row(), load });
      await waitFor(() => expect(screen.getByTestId("detail-error").dataset.code).toBe(code));
      expect(screen.getByTestId("detail-title").textContent).toBe("Row title");
      unmount();
    }
  });

  it("a late answer for a previous PR is not shown for the new one", async () => {
    type R = Result<PrDetailView_Serialize, DetailError>;
    let resolveOld: (v: R) => void = () => {};
    const load = vi.fn((id: string): Promise<R> =>
      id === "PR_D" ? new Promise<R>((r) => (resolveOld = r)) : Promise.resolve({ error: "NotFound" }),
    );
    const r = render(InboxDetail, { row: row(), load });
    await r.rerender({ row: inboxRow({ node_id: "PR_OTHER", title: "Other" }), load });
    resolveOld({ ok: detail() });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("failed"));
    expect(screen.getByTestId("detail-title").textContent).toBe("Other");
  });
});

// --- the App wires the pane to its Api wrapper ---
describe("U9 (#117): the pane loads through the App's Api wrapper", () => {
  it("opening a PR in the App calls api.getPrDetail with its id and shows the stored title", async () => {
    const api = mockApi();
    const r = inboxRow({ node_id: "PR_D", title: "Row title" });
    api.inbox = { rows: { NeedsMe: [r] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    api.getPrDetailImpl = async () => ({ ok: detail() });
    render(App, { api });
    await waitFor(() => expect(screen.queryAllByRole("option").length).toBe(1));
    await fireEvent.keyDown(document.body, { key: "j" });
    await fireEvent.keyDown(screen.getByRole("listbox", { name: "Inbox" }), { key: "Enter" });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    expect(api.calls.getPrDetail).toEqual(["PR_D"]);
    expect(screen.getByTestId("detail-title").textContent).toBe("Stored title from detail");
  });
});
