import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import UpdateSettings from "./UpdateSettings.svelte";
import { createUpdater, type UpdaterApi } from "./updater";

function api(over: Partial<UpdaterApi> = {}): UpdaterApi {
  return {
    check: vi.fn(async () => ({ ok: null })),
    install: vi.fn(async () => ({ ok: null as null })),
    restart: vi.fn(async () => {}),
    getChecks: vi.fn(async () => true),
    setChecks: vi.fn(async () => ({ ok: null as null })),
    version: vi.fn(async () => "0.2.0"),
    ...over,
  };
}

async function mounted(over: Partial<UpdaterApi> = {}) {
  const a = api(over);
  const updater = createUpdater(a, { now: () => Date.UTC(2026, 11, 20, 12) });
  render(UpdateSettings, { updater, formatTime: () => "just now" });
  await screen.findByText("Octoloco 0.2.0");
  return { a, updater };
}

describe("UpdateSettings", () => {
  it("shows the version and that nothing was checked yet", async () => {
    await mounted();
    expect(screen.getByTestId("update-status").textContent).toContain("Not checked yet");
  });

  it("Check for updates reports up to date, and when", async () => {
    await mounted();
    await fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() => expect(screen.getByTestId("update-status").textContent).toContain("latest version"));
  });

  it("reports a failed check", async () => {
    await mounted({ check: vi.fn(async () => ({ err: "Unavailable" as const })) });
    await fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() => expect(screen.getByTestId("update-status").textContent).toContain("Could not reach"));
  });

  it("reports a found version", async () => {
    await mounted({ check: vi.fn(async () => ({ ok: { version: "0.3.0", current: "0.2.0", notes: null } })) });
    await fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() => expect(screen.getByTestId("update-status").textContent).toContain("Version 0.3.0 is available"));
  });

  it("the automatic-check switch stores its value and reverts on failure", async () => {
    const { a } = await mounted();
    const box = screen.getByLabelText("Check automatically") as HTMLInputElement;
    await waitFor(() => expect(box.checked).toBe(true));
    await fireEvent.click(box);
    await waitFor(() => expect(a.setChecks).toHaveBeenCalledWith(false));
    (a.setChecks as ReturnType<typeof vi.fn>).mockResolvedValue({ err: "Database" });
    await fireEvent.click(box);
    await screen.findByRole("alert");
    await waitFor(() => expect(box.checked).toBe(false));
  });

  it("Report an issue opens the bug form with the version", async () => {
    const openUrl = vi.fn(async () => true);
    const updater = createUpdater(api(), { now: () => 0 });
    render(UpdateSettings, { updater, formatTime: () => "x", openUrl });
    await screen.findByText("Octoloco 0.2.0");
    await fireEvent.click(screen.getAllByRole("button", { name: "Report an issue" })[0]);
    expect(openUrl).toHaveBeenCalledTimes(1);
    const u = new URL((openUrl.mock.calls[0] as unknown as [string])[0]);
    expect(u.pathname).toBe("/tomheller/octoloco/issues/new");
    expect(u.searchParams.get("version")).toBe("0.2.0");
  });
});
