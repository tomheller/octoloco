import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { pick } from "../ui/testSelect";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "../../App.svelte";
import Settings from "./Settings.svelte";
import { mockApi } from "./mockApi";
import { storedGhResult } from "../status/storedGh";
import { GH_OK, storedFrom } from "./mockApi";

// U35: testCommand stands in for the typed testConfiguredCommand binding.
const { testCommand } = vi.hoisted(() => ({ testCommand: vi.fn() }));
vi.mock("../bindings", async (orig) => {
  const real = await orig<typeof import("../bindings")>();
  return { ...real, commands: { ...real.commands, testConfiguredCommand: testCommand } };
});

const gh = storedGhResult(storedFrom({ ok: GH_OK }))!;

async function loaded(api = mockApi()) {
  render(Settings, { api, gh, ghPhase: "done" });
  await waitFor(() => expect((screen.getByLabelText("Stale days") as HTMLInputElement).disabled).toBe(false));
  return api;
}

describe("notification controls", () => {
  it("notification controls render the sound, reason filter and quiet hours controls in Settings", async () => {
    await loaded();
    expect(await screen.findByLabelText("Sound alerts")).toBeTruthy();
    expect(screen.getByLabelText("CI failing")).toBeTruthy();
    expect(screen.getByLabelText("Enable quiet hours")).toBeTruthy();
  });
});

describe("notifications toggle", () => {
  it("notifications toggle renders as an opt-in checkbox, off by default", async () => {
    await loaded();
    const box = screen.getByLabelText("Notifications") as HTMLInputElement;
    expect(box.type).toBe("checkbox");
    expect(box.checked).toBe(false);
  });

  it("notifications toggle calls set_notifications_enabled on change", async () => {
    const api = await loaded();
    const box = screen.getByLabelText("Notifications") as HTMLInputElement;
    await fireEvent.click(box);
    await waitFor(() => expect(api.setNotificationsEnabledCalls).toEqual([true]));
    expect(box.checked).toBe(true);
    await fireEvent.click(box);
    await waitFor(() => expect(api.setNotificationsEnabledCalls).toEqual([true, false]));
  });

  it("notifications toggle shows the stored value on open", async () => {
    const api = mockApi();
    api.notificationsEnabled = true;
    await loaded(api);
    await waitFor(() => expect((screen.getByLabelText("Notifications") as HTMLInputElement).checked).toBe(true));
  });
});

describe("U17 settings screen", () => {
  it("shows every setting", async () => {
    await loaded();
    expect((screen.getByLabelText("Stale days") as HTMLInputElement).value).toBe("14");
    expect(screen.getByRole("combobox", { name: "Sync interval" }).textContent).toContain("Every 5 minutes");
    expect(screen.getByRole("combobox", { name: "Closed-PR check interval" }).textContent).toContain("Every 10 minutes");
    expect((screen.getByLabelText("Code root") as HTMLInputElement).value).toBe("~/code");
    expect(screen.getByTestId("root-hint").textContent).toContain("~/code/<org>/<repo>");
    expect((screen.getByLabelText(/Muted bots/) as HTMLTextAreaElement).value).toBe("dependabot[bot]");
    expect((screen.getByLabelText("Editor") as HTMLInputElement).value).toBe("code");
    expect((screen.getByLabelText("Terminal") as HTMLInputElement).value).toBe("alacritty");
  });

  it("saves edited values through the typed command", async () => {
    const api = await loaded();
    await fireEvent.input(screen.getByLabelText("Stale days"), { target: { value: "30" } });
    await pick("Sync interval", "60");
    await pick("Closed-PR check interval", "3600");
    await fireEvent.input(screen.getByLabelText("Code root"), { target: { value: "/w" } });
    await fireEvent.input(screen.getByLabelText(/Muted bots/), { target: { value: "a[bot]\nb[bot]" } });
    await fireEvent.input(screen.getByLabelText("Editor"), { target: { value: "vim" } });
    await fireEvent.input(screen.getByLabelText("Terminal"), { target: { value: "kitty" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.setSettingsCalls.length).toBe(1));
    expect(api.setSettingsCalls[0]).toEqual({
      stale_days: 30,
      sync_interval_s: 60,
      sweep_interval_s: 3600,
      worktree_root: "/w",
      muted_bots: ["a[bot]", "b[bot]"],
      ignored_checks: [],
      hide_drafts: false,
      editor: "vim",
      terminal: "kitty",
    });
    await screen.findByText("Settings saved.");
  });

  it("refuses to save an empty stale-days field instead of turning staleness off", async () => {
    const api = await loaded();
    await fireEvent.input(screen.getByLabelText("Stale days"), { target: { value: "" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await screen.findByText("Stale days must be a whole number, 0 or more.");
    expect(api.setSettingsCalls.length).toBe(0);
  });

  it("shows gh authentication and rate limits", async () => {
    await loaded();
    expect(screen.getByTestId("settings-gh-auth").textContent).toContain("Authenticated as tosca");
    const t = screen.getByTestId("settings-rate-limits");
    expect(t.textContent).toContain("core");
    expect(t.textContent).toContain("4,999");
  });

  it("shows a typed message without backend text on failure", async () => {
    const api = mockApi();
    api.setSettingsImpl = async () => ({ error: "InvalidEditor" });
    await loaded(api);
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByTestId("settings-message")).textContent).toBe("The editor command is not valid.");
    api.setSettingsImpl = async () => {
      throw new Error("sqlite: /secret/path");
    };
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.getByTestId("settings-message").textContent).toBe("Settings could not be saved."));
    expect(document.body.textContent).not.toContain("secret");
  });
});

describe("U17 settings navigation", () => {
  it("opens from the sidebar, marks it current, and shows saved values after returning", async () => {
    const api = mockApi();
    render(App, { api });
    const link = () => screen.getByRole("link", { name: /Settings/ });
    expect(link().getAttribute("aria-current")).toBeNull();
    await fireEvent.click(link());
    await waitFor(() => expect((screen.getByLabelText("Editor") as HTMLInputElement).disabled).toBe(false));
    expect(link().getAttribute("aria-current")).toBe("page");
    await fireEvent.input(screen.getByLabelText("Editor"), { target: { value: "hx" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.setSettingsCalls.length).toBe(1));
    await fireEvent.click(screen.getByRole("link", { name: "Inbox" }));
    await waitFor(() => expect(screen.queryByLabelText("Editor")).toBeNull());
    await fireEvent.click(link());
    await waitFor(() => expect((screen.getByLabelText("Editor") as HTMLInputElement).value).toBe("hx"));
  });
});

describe("U34 theme choices", () => {
  it("offers System, Forced Light and Forced Dark and sets data-theme at once", async () => {
    document.documentElement.removeAttribute("data-theme");
    await loaded();
    const labels = Array.from(screen.getByTestId("settings-theme").querySelectorAll("label")).map((l) => l.textContent?.trim());
    expect(labels).toEqual(["System", "Forced Light", "Forced Dark"]);
    await fireEvent.click(screen.getByLabelText("Forced Dark"));
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    await fireEvent.click(screen.getByLabelText("Forced Light"));
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    await fireEvent.click(screen.getByLabelText("System"));
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
  });
});

describe("U35 settings Test button", () => {
  beforeEach(() => {
    testCommand.mockReset();
  });

  it("is off while the editor field holds an edit that is not saved yet", async () => {
    await loaded();
    const btn = screen.getByRole("button", { name: "Test editor" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(false);
    await fireEvent.input(screen.getByLabelText("Editor"), { target: { value: "other-editor" } });
    expect(btn.disabled).toBe(true);
    expect(btn.title).toBe("Save to test this command");
    expect(testCommand).not.toHaveBeenCalled();
  });

  it("runs the saved editor command and shows its exit status", async () => {
    testCommand.mockResolvedValue(0);
    await loaded();
    await fireEvent.click(screen.getByRole("button", { name: "Test editor" }));
    expect(testCommand).toHaveBeenCalledWith("Editor");
    expect((await screen.findByTestId("settings-test-status")).textContent).toBe("Test passed: the command ran.");
    expect(screen.getByTestId("settings-test-exit").textContent).toBe("Exit status 0");
  });

  it("runs the saved terminal command and shows a non-zero exit status", async () => {
    testCommand.mockResolvedValue(3);
    await loaded();
    await fireEvent.click(screen.getByRole("button", { name: "Test terminal" }));
    expect(testCommand).toHaveBeenCalledWith("Terminal");
    expect((await screen.findByTestId("settings-test-status")).textContent).toBe("Test failed: the command did not run successfully.");
    expect(screen.getByTestId("settings-test-exit").textContent).toBe("Exit status 3");
  });

  it("control characters in the input show a typed error without echoing them", async () => {
    testCommand.mockResolvedValue(0);
    await loaded();
    const bad = "code\u0007--evil\u001b[2J";
    await fireEvent.input(screen.getByLabelText("Editor"), { target: { value: bad } });
    await fireEvent.click(screen.getByRole("button", { name: "Test editor" }));
    expect((await screen.findByTestId("settings-test-status")).textContent).toBe("The command has invalid characters.");
    expect(testCommand).not.toHaveBeenCalled();
    expect(screen.queryByTestId("settings-test-exit")).toBeNull();
    expect(screen.getByTestId("settings-test-status").textContent).not.toContain("evil");
    expect(document.body.textContent).not.toContain("evil");
  });

  it("a backend InvalidCharacters refusal shows the typed error, not backend text", async () => {
    testCommand.mockRejectedValue("InvalidCharacters");
    await loaded();
    await fireEvent.click(screen.getByRole("button", { name: "Test terminal" }));
    expect((await screen.findByTestId("settings-test-status")).textContent).toBe("The command has invalid characters.");
    expect(screen.queryByTestId("settings-test-exit")).toBeNull();
  });
});
