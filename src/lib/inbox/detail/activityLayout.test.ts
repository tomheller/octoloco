// How the Activity and Review threads tabs read: relative times, what is new,
// folded history, and comments that were stored cut short.
import { render, screen, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import type { Event, Thread_Serialize } from "../../bindings";
import ActivityTimeline from "./ActivityTimeline.svelte";
import ReviewThreads from "./ReviewThreads.svelte";
import { timeAgo } from "./timeline";

const NOW = Date.parse("2026-11-18T12:00:00Z");
const ev = (id: string, hour: string): Event => ({ id, kind: "COMMIT_PUSHED", actor_login: "bob", actor_is_bot: false, occurred_at: `2026-11-18T${hour}:00:00Z`, head_sha: null, payload: null });
const thread = (id: string, resolved: boolean, body: string): Thread_Serialize => ({
  id, path: "src/a.ts", line: 1, is_resolved: resolved, is_outdated: false, fresh: 0,
  comments: [{ id: `${id}c`, author_login: "bob", body, url: null, created_at: "2026-11-18T09:00:00Z" }],
});

describe("activity timeline layout", () => {
  it("shows how long ago, keeping the exact time on the element", () => {
    render(ActivityTimeline, { props: { events: [ev("a", "09")], now: NOW } });
    const time = screen.getByTestId("timeline-item").querySelector("time")!;
    expect(time.textContent).toBe("3h ago");
    expect(time.getAttribute("datetime")).toBe("2026-11-18T09:00:00Z");
    expect(timeAgo("2026-11-18T11:59:30Z", NOW)).toBe("just now");
  });

  it("lists newest first, with a line under what is new since the last look", () => {
    render(ActivityTimeline, { props: { events: [ev("a", "09"), ev("b", "10"), ev("c", "11")], newEvents: 2, now: NOW } });
    const rows = [...screen.getByTestId("detail-timeline").children].map((r) => (r as HTMLElement).dataset.key ?? "new");
    expect(rows).toEqual(["event:c", "event:b", "new", "event:a"]);
  });

  it("lists a review once, though it is stored as an event too, and puts the line under it", () => {
    const at = "2026-11-18T10:00:00Z";
    const events: Event[] = [ev("a", "09"), { ...ev("R1", "10"), kind: "REVIEW" }, { ...ev("c1", "11"), kind: "COMMENT" }];
    render(ActivityTimeline, {
      props: { events, reviews: [{ id: "R1", author_login: "bob", state: "APPROVED", commit_sha: null, submitted_at: at }], newEvents: 2, now: NOW },
    });
    const rows = [...screen.getByTestId("detail-timeline").children].map((r) => (r as HTMLElement).dataset.key ?? "new");
    expect(rows).toEqual(["event:c1", "review:R1", "new", "event:a"]);
    expect(screen.getAllByTestId("timeline-item")[0].textContent).toContain("commented");
  });

  it("draws no line when nothing is new, or everything is", () => {
    render(ActivityTimeline, { props: { events: [ev("a", "09")], newEvents: 1, now: NOW } });
    expect(screen.queryByTestId("timeline-new")).toBeNull();
  });
});

describe("review thread layout", () => {
  it("folds resolved threads and leaves unresolved ones open", () => {
    render(ReviewThreads, { threads: [thread("open", false, "x"), thread("old", true, "y")], now: NOW });
    expect(screen.getAllByTestId("thread").map((t) => t.querySelector("details")!.open)).toEqual([true, false]);
  });

  it("says when a comment was stored shortened", () => {
    render(ReviewThreads, { threads: [thread("long", false, "a".repeat(280)), thread("short", false, "fine")], prUrl: "https://github.com/a/b/pull/1", now: NOW });
    const [long, short] = screen.getAllByTestId("thread");
    expect(within(long).getByText(/a…$/)).toBeTruthy();
    expect(long.textContent).toContain("Shortened here");
    expect(short.textContent).not.toContain("Shortened");
  });
});
