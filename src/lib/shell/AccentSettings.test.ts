import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import Settings from "./Settings.svelte";
import { mockApi, GH_OK, storedFrom } from "./mockApi";
import { storedGhResult } from "../status/storedGh";

const gh = storedGhResult(storedFrom({ ok: GH_OK }))!;
const accentStyle = () => document.getElementById("octoloco-accent");

async function open() {
  render(Settings, { api: mockApi(), gh, ghPhase: "done" });
  return screen.findByTestId("settings-accent");
}

describe("Settings accent colour", () => {
  beforeEach(() => {
    accentStyle()?.remove();
    localStorage.clear();
  });

  it("starts on indigo with Reset disabled", async () => {
    await open();
    expect(screen.getByRole("radio", { name: "Ultramarine" }).getAttribute("aria-checked")).toBe("true");
    expect((screen.getByRole("button", { name: "Reset" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("choosing a preset applies and saves it at once, Reset undoes it", async () => {
    await open();
    await fireEvent.click(screen.getByRole("radio", { name: "Teal" }));
    expect(accentStyle()?.textContent).toContain("--primary");
    expect(localStorage.getItem("octoloco.accent")).toBe("#0F766E");
    expect(screen.getByRole("radio", { name: "Teal" }).getAttribute("aria-checked")).toBe("true");
    await fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    await waitFor(() => expect(accentStyle()).toBeNull());
    expect(localStorage.getItem("octoloco.accent")).toBeNull();
  });

  it("the custom picker applies any colour", async () => {
    await open();
    await fireEvent.input(screen.getByLabelText("Custom accent color"), { target: { value: "#aa3355" } });
    expect(localStorage.getItem("octoloco.accent")).toBe("#AA3355");
    expect(accentStyle()).not.toBeNull();
  });
});
