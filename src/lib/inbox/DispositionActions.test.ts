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
    await fireEvent.change(screen.getByLabelText("Snooze duration"), { target: { value: "1h" } });
    await fireEvent.click(screen.getByTestId("snooze"));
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
    ["snooze", "Snoozed until tomorrow at 08:00."],
    ["toggle-pin", "Pinned."],
  ])("the %s path shows the undo toast and dismisses it at 6000 ms", async (testId, message) => {
    vi.useFakeTimers({ shouldAdvanceTime: false });
    setup();
    await fireEvent.click(screen.getByTestId(testId));
    await vi.advanceTimersByTimeAsync(0);
    expect(screen.getByTestId("undo-toast").textContent).toContain(message);
    await vi.advanceTimersByTimeAsync(5999);
    expect(screen.queryByTestId("undo-toast")).not.toBeNull();
    await vi.advanceTimersByTimeAsync(1);
    expect(screen.queryByTestId("undo-toast")).toBeNull();
  });
});

describe("U45: snooze presets", () => {
  const tomorrow8 = () => {
    const d = new Date(NOW);
    return new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1, 8, 0, 0, 0).toISOString().replace(/\.\d{3}Z$/, "Z");
  };

  it("clause 1: the snooze menu offers 1 hour, 4 hours, tomorrow and custom", () => {
    setup();
    const options = Array.from((screen.getByLabelText("Snooze duration") as HTMLSelectElement).options).map((o) => [o.value, o.textContent]);
    expect(options).toEqual([["1h", "1 hour"], ["4h", "4 hours"], ["tomorrow", "Tomorrow"], ["custom", "Custom"]]);
  });

  it("clause 1: 4 hours snoozes four hours from now", async () => {
    const { api } = setup();
    await fireEvent.change(screen.getByLabelText("Snooze duration"), { target: { value: "4h" } });
    await fireEvent.click(screen.getByTestId("snooze"));
    await waitFor(() => expect(api.calls.snooze).toEqual([["PR_A", "2026-11-22T16:00:00Z"]]));
  });

  it("clause 2: tomorrow snoozes until 08:00 local the next day", async () => {
    const { api } = setup();
    await fireEvent.change(screen.getByLabelText("Snooze duration"), { target: { value: "tomorrow" } });
    await fireEvent.click(screen.getByTestId("snooze"));
    await waitFor(() => expect(api.calls.snooze).toEqual([["PR_A", tomorrow8()]]));
    const until = new Date(api.calls.snooze[0][1]);
    expect([until.getHours(), until.getMinutes()]).toEqual([8, 0]);
    expect(until.getDate()).toBe(new Date(new Date(NOW).getFullYear(), new Date(NOW).getMonth(), new Date(NOW).getDate() + 1).getDate());
  });

  it("clause 3: custom snoozes until the picked date and time", async () => {
    const { api } = setup();
    await fireEvent.change(screen.getByLabelText("Snooze duration"), { target: { value: "custom" } });
    await fireEvent.input(screen.getByLabelText("Snooze until"), { target: { value: "2026-12-01T09:30" } });
    await fireEvent.click(screen.getByTestId("snooze"));
    await waitFor(() => expect(api.calls.snooze).toEqual([["PR_A", new Date("2026-12-01T09:30").toISOString().replace(/\.\d{3}Z$/, "Z")]]));
  });

  it("clause 3: custom with no time or a past time snoozes nothing", async () => {
    const { api } = setup();
    await fireEvent.change(screen.getByLabelText("Snooze duration"), { target: { value: "custom" } });
    await fireEvent.click(screen.getByTestId("snooze"));
    expect((await screen.findByRole("alert")).textContent).toContain("future");
    await fireEvent.input(screen.getByLabelText("Snooze until"), { target: { value: "2020-01-01T00:00" } });
    await fireEvent.click(screen.getByTestId("snooze"));
    expect(api.calls.snooze).toEqual([]);
  });
});
