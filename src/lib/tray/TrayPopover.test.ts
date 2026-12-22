// N9: the tray view shows the Needs-me count and five rows; Open inbox focuses
// the main window. Mounted through Root with ?view=tray, as the popover loads it.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import Root from "../../Root.svelte";
import { inboxRow } from "../inbox/fixtures";
import { mockApi } from "../shell/mockApi";

const rows = [1, 2, 3, 4, 5].map((n) => inboxRow({ node_id: `PR_${n}`, number: n, title: `Review ${n}`, repo_full_name: "acme/web" }));

function tray(search: string) {
  const api = mockApi();
  api.trayView = { needs_me: 12, rows };
  api.inbox = { rows: { NeedsMe: [rows[0]], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
  const focusMain = vi.fn();
  render(Root, { api, search, focusMain });
  return { api, focusMain };
}

describe("N9: tray popover", () => {
  it("?view=tray renders the count from tray_popover_view", async () => {
    tray("?view=tray");
    expect((await screen.findByTestId("tray-count")).textContent).toContain("12");
  });

  it("?view=tray renders five rows from tray_popover_view", async () => {
    tray("?view=tray");
    const list = await screen.findByTestId("tray-rows");
    expect(within(list).getAllByRole("listitem").map((li) => li.getAttribute("data-node"))).toEqual(["PR_1", "PR_2", "PR_3", "PR_4", "PR_5"]);
  });

  it("Open inbox focuses the main window", async () => {
    const { focusMain } = tray("?view=tray");
    await fireEvent.click(await screen.findByRole("button", { name: "Open inbox" }));
    expect(focusMain).toHaveBeenCalledOnce();
  });

  it("the normal app does not show the tray view", async () => {
    const { api } = tray("");
    await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
    expect(screen.queryByTestId("tray-count")).toBeNull();
    expect(screen.queryByRole("button", { name: "Open inbox" })).toBeNull();
    expect(api.calls.inboxCounts).toBeGreaterThan(0);
  });
});
