// U35 (#172): the Settings "Test" buttons run the saved editor or terminal
// command through testConfiguredCommand and show a fixed status message.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import Settings from "./Settings.svelte";
import { mockApi } from "./mockApi";

const { testConfiguredCommand } = vi.hoisted(() => ({ testConfiguredCommand: vi.fn() }));

vi.mock("../bindings", async (orig) => {
  const real = await orig<typeof import("../bindings")>();
  return { ...real, commands: { ...real.commands, testConfiguredCommand } };
});

async function loaded() {
  const api = mockApi();
  render(Settings, { api, gh: null, ghPhase: "idle" });
  await waitFor(() => expect((screen.getByLabelText("Stale days") as HTMLInputElement).disabled).toBe(false));
  return api;
}

describe("U35 settings test buttons", () => {
  beforeEach(() => {
    testConfiguredCommand.mockReset();
  });

  it("Test editor runs the Editor command and shows a passed message", async () => {
    testConfiguredCommand.mockResolvedValue(0);
    await loaded();
    await fireEvent.click(screen.getByRole("button", { name: "Test editor" }));
    expect(testConfiguredCommand).toHaveBeenCalledWith("Editor");
    expect((await screen.findByTestId("settings-test-status")).textContent).toBe("Test passed: the command ran.");
  });

  it("Test terminal runs the Terminal command", async () => {
    testConfiguredCommand.mockResolvedValue(0);
    await loaded();
    await fireEvent.click(screen.getByRole("button", { name: "Test terminal" }));
    expect(testConfiguredCommand).toHaveBeenCalledWith("Terminal");
    await screen.findByTestId("settings-test-status");
  });

  it("a non-zero exit shows a fixed failed message", async () => {
    testConfiguredCommand.mockResolvedValue(2);
    await loaded();
    await fireEvent.click(screen.getByRole("button", { name: "Test editor" }));
    expect((await screen.findByTestId("settings-test-status")).textContent).toBe("Test failed: the command did not run successfully.");
  });

  it("typed errors show fixed text and never backend text", async () => {
    testConfiguredCommand.mockRejectedValue("SpawnFailed");
    await loaded();
    await fireEvent.click(screen.getByRole("button", { name: "Test terminal" }));
    expect((await screen.findByTestId("settings-test-status")).textContent).toBe("The command could not be started.");

    testConfiguredCommand.mockRejectedValue(new Error("exec /secret/bin: permission denied"));
    await fireEvent.click(screen.getByRole("button", { name: "Test terminal" }));
    await waitFor(() => expect(screen.getByTestId("settings-test-status").textContent).toBe("The test could not run."));
    expect(document.body.textContent).not.toContain("secret");
  });
});
