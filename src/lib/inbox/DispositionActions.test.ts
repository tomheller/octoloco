// U8 (#150): local disposition controls pass typed commands and their undo tokens.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { UndoToken_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { inboxRow } from "./fixtures";
import DispositionActions from "./DispositionActions.svelte";

const NOW = Date.parse("2026-11-22T12:00:00Z");
const token: UndoToken_Serialize = {
  pr_id: "PR_A",
  disposition: "INBOX",
  pinned: false,
  done_at: null,
  snoozed_until: null,
  handled_until: null,
};

/** Opens the one Snooze menu and picks a preset from it. */
async function choose(id: string) {
  await fireEvent.click(screen.getByTestId("snooze"));
  const opt = document.querySelector<HTMLElement>(`[data-snooze="${id}"]`);
  await fireEvent.click(opt!);
}

function setup(pinned = false) {
  const api = mockApi();
  api.dispositionImpl = vi.fn(async () => ({ ok: { ...token } }));
  const refresh = vi.fn(async () => {});
  const rendered = render(DispositionActions, { row: inboxRow({ node_id: "PR_A", pinned }), api, refresh, now: NOW });
  return { api, refresh, ...rendered };
}

afterEach(() => vi.useRealTimers());

describe("U8 (#150): local disposition actions", () => {
  it("marks done locally, offers undo, and passes the returned token back", async () => {
    const { api, refresh } = setup();
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    let state: UndoToken_Serialize = { ...token };
    api.dispositionImpl = vi.fn(async (action, _prId, _until, undoToken) => {
      const previous = { ...state };
      if (action === "undo" && undoToken) state = { ...undoToken };
      else if (action === "markDone") state = { ...state, disposition: "DONE", done_at: "2026-11-22T12:00:00Z" };
      return { ok: previous };
    });
    await fireEvent.click(screen.getByTestId("mark-done"));
    await waitFor(() => expect(api.calls.markDone).toEqual(["PR_A"]));
    expect(state.disposition).toBe("DONE");
    expect(screen.getByTestId("undo-toast").textContent).toContain("Marked done.");
    expect(refresh).toHaveBeenCalledTimes(1);

    await fireEvent.click(screen.getByTestId("undo"));
    await waitFor(() => expect(api.calls.undo).toEqual([token]));
    await waitFor(() => expect(refresh).toHaveBeenCalledTimes(2));
    expect(state).toEqual(token);
    expect(screen.getByTestId("undo-notice").textContent).toContain("Action undone.");
    expect(refresh).toHaveBeenCalledTimes(2);
    expect(api.calls.refresh).toBe(0);
    expect(fetchSpy).not.toHaveBeenCalled();
    fetchSpy.mockRestore();
  });

  it("offers snooze durations and sends the selected UTC deadline", async () => {
    const { api, refresh } = setup();
    await choose("1h");
    await waitFor(() => expect(api.calls.snooze).toEqual([["PR_A", "2026-11-22T13:00:00Z"]]));
    expect(screen.getByTestId("undo-toast").textContent).toContain("Snoozed for 1 hour.");
    expect(refresh).toHaveBeenCalledTimes(1);
  });

  it("pins and unpins using the local commands", async () => {
    const first = setup();
    await fireEvent.click(screen.getByTestId("toggle-pin"));
    await waitFor(() => expect(first.api.calls.pin).toEqual(["PR_A"]));
    first.unmount();

    // The pinned state comes from the refreshed row on the next render.
    const api = mockApi();
    api.dispositionImpl = vi.fn(async () => ({ ok: { ...token, pinned: true } }));
    const refresh = vi.fn(async () => {});
    const row = inboxRow({ node_id: "PR_B", pinned: true });
    const { unmount } = render(DispositionActions, { row, api, refresh, now: NOW });
    await fireEvent.click(screen.getByTestId("toggle-pin"));
    await waitFor(() => expect(api.calls.unpin).toEqual(["PR_B"]));
    expect(refresh).toHaveBeenCalledTimes(1);
    unmount();
  });

  it("shows a safe error and keeps the action local when the command fails", async () => {
    const { api, refresh } = setup();
    api.dispositionImpl = vi.fn(async () => ({ error: "Database" as const }));
    await fireEvent.click(screen.getByTestId("mark-done"));
    expect((await screen.findByRole("alert")).textContent).toContain("This local action could not be saved.");
    expect(refresh).not.toHaveBeenCalled();
    expect(api.calls.refresh).toBe(0);
  });

  it.each([
    ["mark-done", "Marked done."],
    ["snooze", "Snoozed until tomorrow at 09:00."],
    ["toggle-pin", "Pinned."],
  ])("the %s path shows the undo toast and dismisses it at 6000 ms", async (testId, message) => {
    vi.useFakeTimers({ shouldAdvanceTime: false });
    setup();
    if (testId === "snooze") await choose("tomorrow");
    else await fireEvent.click(screen.getByTestId(testId));
    await vi.advanceTimersByTimeAsync(0);
    expect(screen.getByTestId("undo-toast").textContent).toContain(message);
    await vi.advanceTimersByTimeAsync(5999);
    expect(screen.queryByTestId("undo-toast")).not.toBeNull();
    await vi.advanceTimersByTimeAsync(1);
    expect(screen.queryByTestId("undo-toast")).toBeNull();
  });
});

describe("U45: one snooze menu", () => {
  const at9 = (days: number, from = NOW) => {
    const d = new Date(from);
    return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days, 9, 0, 0, 0).toISOString().replace(/\.\d{3}Z$/, "Z");
  };

  it("shows a single Snooze button; the presets live in its menu", async () => {
    setup();
    expect(screen.getAllByRole("button", { name: /snooze/i })).toHaveLength(1);
    expect(screen.queryByRole("combobox")).toBeNull();
    await fireEvent.click(screen.getByTestId("snooze"));
    const ids = [...document.querySelectorAll("[data-snooze]")].map((e) => e.getAttribute("data-snooze"));
    expect(ids).toEqual(["1h", "4h", "tomorrow", "week", "custom"]);
  });

  it("4 hours snoozes four hours from now", async () => {
    const { api } = setup();
    await choose("4h");
    await waitFor(() => expect(api.calls.snooze).toEqual([["PR_A", "2026-11-22T16:00:00Z"]]));
  });

  it("tomorrow snoozes until 09:00 local the next day", async () => {
    const { api } = setup();
    await choose("tomorrow");
    await waitFor(() => expect(api.calls.snooze).toEqual([["PR_A", at9(1)]]));
  });

  it("next week snoozes until Monday 09:00 local", async () => {
    const { api } = setup();
    await choose("week");
    await waitFor(() => expect(api.calls.snooze).toHaveLength(1));
    const until = new Date(api.calls.snooze[0][1]);
    expect([until.getDay(), until.getHours(), until.getMinutes()]).toEqual([1, 9, 0]);
    expect(until.getTime()).toBeGreaterThan(NOW);
  });

  it("custom reveals a date and time, and snoozes nothing until it is in the future", async () => {
    const { api } = setup();
    await choose("custom");
    const input = document.querySelector<HTMLInputElement>('input[type="datetime-local"]')!;
    const confirm = input.parentElement!.querySelector<HTMLButtonElement>("button.go")!;
    expect(confirm.disabled).toBe(true);
    await fireEvent.input(input, { target: { value: "2026-11-22T11:00" } });
    expect(confirm.disabled).toBe(true);
    await fireEvent.input(input, { target: { value: "2026-12-01T09:30" } });
    await fireEvent.click(confirm);
    await waitFor(() => expect(api.calls.snooze).toEqual([["PR_A", new Date("2026-12-01T09:30").toISOString().replace(/\.\d{3}Z$/, "Z")]]));
  });

  it("remembers the last preset for Enter", async () => {
    setup();
    await choose("4h");
    expect(localStorage.getItem("octoloco.snooze.last")).toBe("4h");
    localStorage.removeItem("octoloco.snooze.last");
  });
});
