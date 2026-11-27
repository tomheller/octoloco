// I14 (#137): Waiting PR follow-up reminders: set, show, clear, due, snooze, dismiss.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { mockApi } from "../shell/mockApi";
import { inboxRow } from "./fixtures";
import FollowUpReminder from "./FollowUpReminder.svelte";

const NOW = Date.parse("2026-11-22T12:00:00Z");

function setup(bucket = "WAITING", stored?: string) {
  const api = mockApi();
  if (stored) api.reminders.set("PR_A", stored);
  const row = inboxRow({ node_id: "PR_A", bucket });
  render(FollowUpReminder, { row, api, now: NOW });
  return { api, row };
}

describe("I14 (#137): Waiting PR follow-up reminders", () => {
  it("sets a reminder and shows its due time", async () => {
    const { api } = setup();
    await fireEvent.change(screen.getByLabelText("Reminder delay"), { target: { value: "1h" } });
    await fireEvent.click(screen.getByTestId("reminder-set"));
    await waitFor(() => expect(api.calls.setPrReminder).toEqual([["PR_A", "2026-11-22T13:00:00Z"]]));
    await waitFor(() => expect(screen.getByTestId("reminder-due").textContent).toContain("2026-11-22T13:00:00Z"));
    expect(screen.getByTestId("follow-up-reminder").getAttribute("data-due")).toBe("false");
    expect(screen.getByTestId("reminder-note").textContent).toContain("never moves this PR into Needs me");
  });

  it("shows a stored reminder's due time and clears it", async () => {
    const { api } = setup("WAITING", "2026-11-23T12:00:00Z");
    await waitFor(() => expect(screen.getByTestId("reminder-due").textContent).toContain("2026-11-23T12:00:00Z"));
    await fireEvent.click(screen.getByTestId("reminder-clear"));
    await waitFor(() => expect(api.calls.clearPrReminder).toEqual(["PR_A"]));
    expect(api.reminders.has("PR_A")).toBe(false);
    await waitFor(() => expect(screen.getByTestId("reminder-set")).toBeTruthy());
  });

  it("surfaces a due reminder while the PR stays Waiting", async () => {
    const { api, row } = setup("WAITING", "2026-11-22T11:00:00Z");
    await waitFor(() => expect(screen.getByTestId("follow-up-reminder").getAttribute("data-due")).toBe("true"));
    expect(screen.getByTestId("reminder-due").textContent).toContain("due since");
    expect(row.bucket).toBe("WAITING");
    expect(api.calls.setPrReminder).toEqual([]);
    expect(api.calls.markDone).toEqual([]);
  });

  it("snoozes a due reminder to a later time", async () => {
    const { api } = setup("WAITING", "2026-11-22T11:00:00Z");
    await waitFor(() => expect(screen.getByTestId("reminder-snooze")).toBeTruthy());
    await fireEvent.change(screen.getByLabelText("Reminder delay"), { target: { value: "3d" } });
    await fireEvent.click(screen.getByTestId("reminder-snooze"));
    await waitFor(() => expect(api.calls.setPrReminder).toEqual([["PR_A", "2026-11-25T12:00:00Z"]]));
    await waitFor(() => expect(screen.getByTestId("follow-up-reminder").getAttribute("data-due")).toBe("false"));
  });

  it("dismisses a due reminder", async () => {
    const { api } = setup("WAITING", "2026-11-22T11:00:00Z");
    await waitFor(() => expect(screen.getByTestId("reminder-dismiss")).toBeTruthy());
    await fireEvent.click(screen.getByTestId("reminder-dismiss"));
    await waitFor(() => expect(api.calls.clearPrReminder).toEqual(["PR_A"]));
    expect(api.reminders.has("PR_A")).toBe(false);
    await waitFor(() => expect(screen.queryByTestId("reminder-due")).toBeNull());
  });

  it("is not offered outside Waiting", () => {
    setup("NEEDS_ME");
    expect(screen.queryByTestId("follow-up-reminder")).toBeNull();
  });
});
