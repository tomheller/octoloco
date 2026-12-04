// U2, U11: "Changed since you last looked" card and Mark seen in the detail pane.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { Event_Serialize } from "../bindings";
import { createViewedStore } from "../stores/viewed";
import { inboxRow, prDetail } from "./fixtures";
import InboxDetail from "./InboxDetail.svelte";

const A = "a".repeat(40);
const B = "b".repeat(40);
const C = "c".repeat(40);
const T0 = Date.UTC(2026, 10, 20, 9, 0);

function push(id: string, sha: string, at: string): Event_Serialize {
  return { id, kind: "COMMIT_PUSHED", actor_login: "alice", actor_is_bot: false, occurred_at: at, head_sha: sha, payload: null };
}
const EVENTS = [push("E1", A, "2026-11-18T09:00:00Z"), push("E2", B, "2026-11-19T09:00:00Z"), push("E3", C, "2026-11-20T09:00:00Z")];

async function open(lastViewed: string | null, head = C) {
  const persist = vi.fn();
  const viewed = createViewedStore({ now: () => T0, persist });
  const load = vi.fn(async () => ({ ok: prDetail({ events: EVENTS }) }));
  render(InboxDetail, { row: inboxRow({ node_id: "PR_D", head_sha: head, last_viewed_sha: lastViewed }), viewed, load });
  await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
  return { viewed, persist };
}

describe("U2/U11: changed since you last looked", () => {
  it("clause 1: new commits since last_viewed_sha show a card naming them", async () => {
    await open(A);
    expect(screen.getByTestId("changed-since")).toBeTruthy();
    expect(screen.getByTestId("changed-since-count").textContent).toBe("2 new commits");
    const names = screen.getAllByTestId("changed-since-commit").map((e) => e.textContent);
    expect(names).toEqual([`${B.slice(0, 7)} by alice`, `${C.slice(0, 7)} by alice`]);
  });

  it("clause 2: Mark seen hides the card and records the view through the viewed store", async () => {
    const { viewed, persist } = await open(A);
    await fireEvent.click(screen.getByTestId("mark-seen"));
    expect(screen.queryByTestId("changed-since")).toBeNull();
    expect(viewed.get("PR_D")?.last_viewed_sha).toBe(C);
    expect(persist).toHaveBeenCalledWith("PR_D", expect.objectContaining({ last_viewed_sha: C }));
  });

  it("clause 3: a PR with nothing new shows no card", async () => {
    await open(C);
    expect(screen.queryByTestId("changed-since")).toBeNull();
  });

  it("clause 3: a PR never viewed shows no card", async () => {
    await open(null);
    expect(screen.queryByTestId("changed-since")).toBeNull();
  });
});
