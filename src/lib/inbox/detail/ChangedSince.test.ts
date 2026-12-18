// U2, U11: the card also lists the non-commit updates counted on the row.
import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import type { Event_Serialize } from "../../bindings";
import ChangedSince from "./ChangedSince.svelte";

const A = "a".repeat(40);
const B = "b".repeat(40);

function ev(id: string, kind: string, at: string, actor = "bob", sha: string | null = null): Event_Serialize {
  return { id, kind, actor_login: actor, actor_is_bot: false, occurred_at: at, head_sha: sha, payload: null };
}
const EVENTS = [
  ev("E1", "COMMIT_PUSHED", "2026-11-18T09:00:00Z", "alice", A),
  ev("E2", "REVIEW_REQUESTED", "2026-11-19T09:00:00Z"),
  ev("E3", "COMMIT_PUSHED", "2026-11-20T09:00:00Z", "alice", B),
  ev("E4", "READY_FOR_REVIEW", "2026-11-21T09:00:00Z", "carol"),
];

describe("ChangedSince other updates", () => {
  it("lists the newest N non-commit events beside the new commits", () => {
    render(ChangedSince, { props: { events: EVENTS, lastViewedSha: A, newEvents: 2 } });
    expect(screen.getByTestId("changed-since-count").textContent).toBe("1 new commit");
    expect(screen.getByTestId("changed-since-other-count").textContent).toBe("1 other update");
    expect(screen.getAllByTestId("changed-since-other").map((e) => e.textContent)).toEqual(["carol: ready for review"]);
  });

  it("shows the card for updates alone, with no new commit", () => {
    render(ChangedSince, { props: { events: EVENTS, lastViewedSha: B, newEvents: 1 } });
    expect(screen.queryByTestId("changed-since-count")).toBeNull();
    expect(screen.getAllByTestId("changed-since-other")).toHaveLength(1);
  });

  it("shows nothing when the row counts no new events and no commit is new", () => {
    render(ChangedSince, { props: { events: EVENTS, lastViewedSha: B, newEvents: 0 } });
    expect(screen.queryByTestId("changed-since")).toBeNull();
  });
});
