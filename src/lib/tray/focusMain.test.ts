// N9: Open inbox's real path. focusMainWindow drives the Tauri window API, and
// the tray window is granted the permissions that API needs.
import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";

const calls: string[] = [];
const win = { show: vi.fn(async () => void calls.push("show")), setFocus: vi.fn(async () => void calls.push("setFocus")) };
const getByLabel = vi.fn(async (label: string) => (calls.push(`getByLabel:${label}`), win));
vi.mock("@tauri-apps/api/window", () => ({ Window: { getByLabel: (l: string) => getByLabel(l) } }));

import { focusMainWindow } from "./focusMain";

describe("N9: Open inbox focuses the main window", () => {
  it("focusMainWindow gets the main window, then shows and focuses it", async () => {
    await focusMainWindow();
    expect(calls).toEqual(["getByLabel:main", "show", "setFocus"]);
  });

  it("the tray window is granted show and set-focus", () => {
    const cap = JSON.parse(readFileSync("src-tauri/capabilities/default.json", "utf8"));
    expect(cap.windows).toContain("tray");
    expect(cap.permissions).toContain("core:window:allow-show");
    expect(cap.permissions).toContain("core:window:allow-set-focus");
  });
});
