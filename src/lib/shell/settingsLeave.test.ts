// U55: unsaved settings are not lost by walking away from the page.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { mockApi } from "./mockApi";

async function onSettings() {
  const api = mockApi();
  render(App, { api, updates: null, worktreesApi: { list: async () => [], remove: async () => {} } });
  await fireEvent.click(await screen.findByRole("link", { name: /Settings/ }));
  const stale = (await screen.findByLabelText("Stale days")) as HTMLInputElement;
  await waitFor(() => expect(stale.disabled).toBe(false));
  return { api, stale };
}
const leave = () => fireEvent.click(screen.getByRole("link", { name: /Repos/ }));
const change = (el: HTMLInputElement) => fireEvent.input(el, { target: { value: "30" } });
const dialog = () => screen.queryByRole("alertdialog");

describe("U55: leaving Settings with unsaved changes", () => {
  beforeEach(() => {
    localStorage.clear();
    localStorage.setItem("octoloco.firstRunDone", "1");
  });

  it("an untouched form, and one put back as it was, leave without asking", async () => {
    const { stale } = await onSettings();
    const before = stale.value;
    await change(stale);
    await fireEvent.input(stale, { target: { value: before } });
    await leave();
    await screen.findByTestId("repos");
    expect(dialog()).toBeNull();
  });

  it("Keep editing and Escape stay, with the change still there", async () => {
    const { stale } = await onSettings();
    await change(stale);
    await leave();
    await fireEvent.click(await screen.findByRole("button", { name: "Keep editing" }));
    await waitFor(() => expect(dialog()).toBeNull());
    await leave();
    await fireEvent.keyDown(await screen.findByRole("alertdialog"), { key: "Escape" });
    await waitFor(() => expect(dialog()).toBeNull());
    expect((screen.getByLabelText("Stale days") as HTMLInputElement).value).toBe("30");
    expect(screen.queryByTestId("repos")).toBeNull();
  });

  it("Discard leaves without storing", async () => {
    const { api, stale } = await onSettings();
    const before = api.settings.stale_days;
    await change(stale);
    await leave();
    await fireEvent.click(await screen.findByRole("button", { name: "Discard" }));
    await screen.findByTestId("repos");
    expect(api.settings.stale_days).toBe(before);
  });

  it("Save in the prompt stores and then leaves", async () => {
    const { api, stale } = await onSettings();
    await change(stale);
    await leave();
    const prompt = await screen.findByRole("alertdialog");
    await fireEvent.click([...prompt.querySelectorAll("button")].find((b) => b.textContent === "Save")!);
    await screen.findByTestId("repos");
    expect(api.settings.stale_days).toBe(30);
  });

  it("a refused save stays on the page and says why", async () => {
    const { stale } = await onSettings();
    await fireEvent.input(stale, { target: { value: "1.5" } });
    await leave();
    const prompt = await screen.findByRole("alertdialog");
    await fireEvent.click([...prompt.querySelectorAll("button")].find((b) => b.textContent === "Save")!);
    await waitFor(() => expect(dialog()).toBeNull());
    expect(screen.getByText(/whole number/)).toBeTruthy();
    expect(screen.queryByTestId("repos")).toBeNull();
  });
});
