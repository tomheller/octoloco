import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import UpdateBanner from "./UpdateBanner.svelte";
import { createUpdater, type UpdateInfo, type UpdaterApi } from "./updater";

const info: UpdateInfo = { version: "0.3.0", current: "0.2.0", notes: null };

function api(over: Partial<UpdaterApi> = {}): UpdaterApi {
  return {
    check: vi.fn(async () => ({ ok: info })),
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
  const updater = createUpdater(a);
  const openUrl = vi.fn(async () => true);
  render(UpdateBanner, { updater, openUrl });
  return { a, updater, openUrl };
}

describe("UpdateBanner", () => {
  it("shows nothing until a newer version is found", async () => {
    const { updater } = await mounted();
    expect(screen.queryByTestId("update-banner")).toBeNull();
    await updater.checkNow();
    expect((await screen.findByTestId("update-banner")).textContent).toContain("Octoloco 0.3.0 is available.");
  });

  it("installing is a choice; then the restart is another", async () => {
    const { a, updater } = await mounted();
    await updater.checkNow();
    expect(a.install).not.toHaveBeenCalled();
    await fireEvent.click(await screen.findByRole("button", { name: "Install update" }));
    await waitFor(() => expect(screen.getByText(/is installed\. Restart to use it/)).toBeTruthy());
    expect(a.restart).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Restart now" }));
    expect(a.restart).toHaveBeenCalledTimes(1);
  });

  it("What's new opens that version's release page", async () => {
    const { updater, openUrl } = await mounted();
    await updater.checkNow();
    await fireEvent.click(await screen.findByRole("button", { name: "What's new" }));
    expect(openUrl).toHaveBeenCalledWith("https://github.com/tomheller/octoloco/releases/tag/v0.3.0");
  });

  it("Later hides it for that version", async () => {
    const { updater } = await mounted();
    await updater.checkNow();
    await fireEvent.click(await screen.findByRole("button", { name: "Later" }));
    await waitFor(() => expect(screen.queryByTestId("update-banner")).toBeNull());
  });

  it("a failed install offers a download link and a retry", async () => {
    const { a, updater, openUrl } = await mounted({ install: vi.fn(async () => ({ err: "Install" as const })) });
    await updater.checkNow();
    await fireEvent.click(await screen.findByRole("button", { name: "Install update" }));
    expect((await screen.findByTestId("update-banner")).textContent).toContain("could not be installed here");
    await fireEvent.click(screen.getByRole("button", { name: "Download from GitHub" }));
    expect(openUrl).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy();
    expect(a.install).toHaveBeenCalledTimes(1);
  });

  it("a bad signature offers no retry", async () => {
    const { updater } = await mounted({ install: vi.fn(async () => ({ err: "BadSignature" as const })) });
    await updater.checkNow();
    await fireEvent.click(await screen.findByRole("button", { name: "Install update" }));
    expect((await screen.findByTestId("update-banner")).textContent).toContain("could not be verified");
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  });
});
