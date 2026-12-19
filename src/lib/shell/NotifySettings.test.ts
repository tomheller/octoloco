import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { pick } from "../ui/testSelect";
import { beforeEach, describe, expect, it, vi } from "vitest";
import NotifySettings from "./NotifySettings.svelte";

const m = vi.hoisted(() => ({
  getSoundAlerts: vi.fn(),
  setSoundAlerts: vi.fn(),
  getNotifyReasons: vi.fn(),
  setNotifyReasons: vi.fn(),
  getQuietHours: vi.fn(),
  setQuietHours: vi.fn(),
  getNotifyDigest: vi.fn(),
  setNotifyDigest: vi.fn(),
  sendTestNotification: vi.fn(),
}));
vi.mock("../bindings", async (orig) => {
  const real = await orig<typeof import("../bindings")>();
  return { ...real, commands: { ...real.commands, ...m } };
});

async function mounted() {
  render(NotifySettings);
  await waitFor(() => expect(m.getQuietHours).toHaveBeenCalled());
  await screen.findByLabelText("Sound alerts");
}

beforeEach(() => {
  Object.values(m).forEach((f) => f.mockReset());
  m.getSoundAlerts.mockResolvedValue(false);
  m.getNotifyReasons.mockResolvedValue([]);
  m.getQuietHours.mockResolvedValue(null);
  m.setSoundAlerts.mockResolvedValue(null);
  m.setNotifyReasons.mockResolvedValue(null);
  m.setQuietHours.mockResolvedValue(null);
  m.getNotifyDigest.mockResolvedValue({ enabled: false, at_min: 540 });
  m.setNotifyDigest.mockResolvedValue(null);
  m.sendTestNotification.mockResolvedValue(null);
});

describe("notify settings controls", () => {
  it("renders the sound, reason filter and quiet hours controls", async () => {
    await mounted();
    expect((screen.getByLabelText("Sound alerts") as HTMLInputElement).checked).toBe(false);
    expect(screen.getByLabelText("CI failing")).toBeTruthy();
    expect(screen.getByLabelText("Enable quiet hours")).toBeTruthy();
    expect(screen.getByRole("group", { name: "Quiet hours start" })).toBeTruthy();
    expect(screen.getByRole("group", { name: "Quiet hours end" })).toBeTruthy();
  });

  it("shows the stored values on open", async () => {
    m.getSoundAlerts.mockResolvedValue(true);
    m.getNotifyReasons.mockResolvedValue(["CI_FAILING"]);
    m.getQuietHours.mockResolvedValue({ start_min: 1320, end_min: 420 });
    render(NotifySettings);
    await waitFor(() => expect((screen.getByLabelText("Sound alerts") as HTMLInputElement).checked).toBe(true));
    await waitFor(() => expect((screen.getByLabelText("CI failing") as HTMLInputElement).checked).toBe(true));
    expect((screen.getByLabelText("Enable quiet hours") as HTMLInputElement).checked).toBe(true);
    expect(screen.getByRole("combobox", { name: "Quiet hours start hour" }).textContent).toContain("22");
    expect(screen.getByRole("combobox", { name: "Quiet hours start minute" }).textContent).toContain("00");
    expect(screen.getByRole("combobox", { name: "Quiet hours end hour" }).textContent).toContain("07");
  });

  it("changing sound calls set_sound_alerts", async () => {
    await mounted();
    await fireEvent.click(screen.getByLabelText("Sound alerts"));
    await waitFor(() => expect(m.setSoundAlerts).toHaveBeenCalledWith(true));
  });

  it("changing a reason calls set_notify_reasons with the checked codes", async () => {
    await mounted();
    await fireEvent.click(screen.getByLabelText("CI failing"));
    await waitFor(() => expect(m.setNotifyReasons).toHaveBeenCalledWith(["CI_FAILING"]));
    await fireEvent.click(screen.getByLabelText("Mentioned"));
    await waitFor(() => expect(m.setNotifyReasons).toHaveBeenLastCalledWith(["CI_FAILING", "MENTIONED"]));
    await fireEvent.click(screen.getByLabelText("CI failing"));
    await waitFor(() => expect(m.setNotifyReasons).toHaveBeenLastCalledWith(["MENTIONED"]));
  });

  it("changing quiet hours calls set_quiet_hours, and clearing sends null", async () => {
    await mounted();
    await fireEvent.click(screen.getByLabelText("Enable quiet hours"));
    await waitFor(() => expect(m.setQuietHours).toHaveBeenCalledWith({ start_min: 1320, end_min: 420 }));
    await pick("Quiet hours start hour", "23");
    await pick("Quiet hours start minute", "30");
    await waitFor(() => expect(m.setQuietHours).toHaveBeenLastCalledWith({ start_min: 1410, end_min: 420 }));
    await fireEvent.click(screen.getByLabelText("Enable quiet hours"));
    await waitFor(() => expect(m.setQuietHours).toHaveBeenLastCalledWith(null));
  });

  it("a failed store reverts the control and shows an error", async () => {
    m.setSoundAlerts.mockRejectedValue("Database");
    await mounted();
    const box = screen.getByLabelText("Sound alerts") as HTMLInputElement;
    await fireEvent.click(box);
    await screen.findByRole("alert");
    await waitFor(() => expect(box.checked).toBe(false));
  });

  it("the test buttons send a silent or a sounding notification and say what happened", async () => {
    await mounted();
    await fireEvent.click(screen.getByTestId("test-notification"));
    await waitFor(() => expect(m.sendTestNotification).toHaveBeenLastCalledWith(false));
    await waitFor(() => expect(screen.getByTestId("test-result").textContent).toContain("Sent."));
    await fireEvent.click(screen.getByTestId("test-sound"));
    await waitFor(() => expect(m.sendTestNotification).toHaveBeenLastCalledWith(true));
    await waitFor(() => expect(screen.getByTestId("test-result").textContent).toContain("with a sound"));
  });

  it("a refused test notification says so", async () => {
    m.sendTestNotification.mockRejectedValue("Failed");
    await mounted();
    await fireEvent.click(screen.getByTestId("test-notification"));
    await waitFor(() => expect(screen.getByTestId("test-result").textContent).toContain("would not show"));
  });
});

describe("daily digest control", () => {
  it("shows the stored setting and stores a switch at once", async () => {
    m.getNotifyDigest.mockResolvedValue({ enabled: false, at_min: 17 * 60 });
    await mounted();
    const box = (await screen.findByLabelText("Daily digest")) as HTMLInputElement;
    expect(box.checked).toBe(false);
    await fireEvent.click(box);
    await waitFor(() => expect(m.setNotifyDigest).toHaveBeenCalledWith({ enabled: true, at_min: 17 * 60 }));
  });

  it("puts the switch back and shows the error when storing fails", async () => {
    m.setNotifyDigest.mockRejectedValue("Database");
    await mounted();
    const box = (await screen.findByLabelText("Daily digest")) as HTMLInputElement;
    await fireEvent.click(box);
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("could not be stored"));
    expect(box.checked).toBe(false);
  });
});
