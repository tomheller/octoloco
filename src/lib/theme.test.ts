// U20 (#40): theme via data-theme on <html>, choice kept across reloads.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App.svelte";
import { THEME_KEY, applyTheme, loadTheme, nextTheme, saveTheme, setTheme } from "./theme";
import { mockApi } from "./shell/mockApi";

const root = () => document.documentElement;

function throwingStorage(): Storage {
  const boom = () => {
    throw new DOMException("denied", "SecurityError");
  };
  return { getItem: boom, setItem: boom, removeItem: boom, clear: boom, key: boom, length: 0 } as Storage;
}

beforeEach(() => {
  localStorage.clear();
  root().removeAttribute("data-theme");
});
afterEach(() => {
  vi.restoreAllMocks();
  root().removeAttribute("data-theme");
});

// --- U3 clause 3 (#40): data-theme on the root element switches the theme ---
describe("U3 clause 3 (#40): data-theme on <html>", () => {
  it("light and dark set data-theme; system removes it so the OS decides", () => {
    applyTheme("dark");
    expect(root().getAttribute("data-theme")).toBe("dark");
    applyTheme("light");
    expect(root().getAttribute("data-theme")).toBe("light");
    applyTheme("system");
    expect(root().hasAttribute("data-theme")).toBe(false);
  });

  it("the title-bar theme buttons switch data-theme and show which is active", async () => {
    render(App, { api: mockApi() });
    const dark = screen.getByRole("button", { name: "dark theme" });
    await fireEvent.click(dark);
    expect(root().getAttribute("data-theme")).toBe("dark");
    expect(dark.getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "system theme" }).getAttribute("aria-pressed")).toBe("false");
    await fireEvent.click(screen.getByRole("button", { name: "light theme" }));
    expect(root().getAttribute("data-theme")).toBe("light");
    await fireEvent.click(screen.getByRole("button", { name: "system theme" }));
    expect(root().hasAttribute("data-theme")).toBe(false);
  });

  it("nextTheme cycles system -> light -> dark -> system", () => {
    expect(nextTheme("system")).toBe("light");
    expect(nextTheme("light")).toBe("dark");
    expect(nextTheme("dark")).toBe("system");
  });
});

// --- U3 clause 3 (#40): the choice is kept ---
describe("U3 clause 3 (#40): the theme choice persists", () => {
  it("a choice made in the UI is stored and re-applied on the next mount", async () => {
    const first = render(App, { api: mockApi() });
    await fireEvent.click(screen.getByRole("button", { name: "dark theme" }));
    expect(localStorage.getItem(THEME_KEY)).toBe("dark");
    first.unmount();
    root().removeAttribute("data-theme"); // simulate a fresh page

    render(App, { api: mockApi() });
    expect(root().getAttribute("data-theme")).toBe("dark");
    expect(screen.getByRole("button", { name: "dark theme" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("save then load round-trips each choice", () => {
    for (const t of ["light", "dark", "system"] as const) {
      saveTheme(t);
      expect(loadTheme()).toBe(t);
    }
  });

  it("missing or garbage stored values fall back to system", () => {
    expect(loadTheme()).toBe("system");
    localStorage.setItem(THEME_KEY, "purple");
    expect(loadTheme()).toBe("system");
  });

  it("a throwing storage never breaks switching", () => {
    const s = throwingStorage();
    expect(loadTheme(s)).toBe("system");
    expect(() => saveTheme("dark", s)).not.toThrow();
    expect(() => setTheme("dark", s)).not.toThrow();
    expect(root().getAttribute("data-theme")).toBe("dark");
  });

  it("the app still switches theme when localStorage throws", async () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("blocked");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("blocked");
    });
    render(App, { api: mockApi() });
    await fireEvent.click(screen.getByRole("button", { name: "dark theme" }));
    expect(root().getAttribute("data-theme")).toBe("dark");
  });

  it("null storage is tolerated", () => {
    expect(loadTheme(null)).toBe("system");
    expect(() => saveTheme("light", null)).not.toThrow();
  });
});

// --- U20 (#51): the localStorage accessor itself throws (blocked site data) ---
describe("U20 clause 2 (#51): reading window.localStorage throws", () => {
  const targets = [globalThis, window] as const;
  let saved: Array<[object, PropertyDescriptor | undefined]> = [];

  beforeEach(() => {
    saved = targets.map((t) => [t, Object.getOwnPropertyDescriptor(t, "localStorage")]);
    for (const t of targets) {
      Object.defineProperty(t, "localStorage", {
        configurable: true,
        get() {
          throw new DOMException("The operation is insecure.", "SecurityError");
        },
      });
    }
  });
  afterEach(() => {
    for (const [t, d] of saved) {
      if (d) Object.defineProperty(t, "localStorage", d);
      else delete (t as { localStorage?: unknown }).localStorage;
    }
  });

  it("touching localStorage really throws in this test", () => {
    expect(() => window.localStorage).toThrow();
    expect(() => localStorage).toThrow();
  });

  it("load, save and set fall back without throwing", () => {
    expect(loadTheme()).toBe("system");
    expect(() => saveTheme("dark")).not.toThrow();
    expect(() => setTheme("light")).not.toThrow();
    expect(root().getAttribute("data-theme")).toBe("light");
  });

  it("the app mounts on system and still switches theme through every choice", async () => {
    render(App, { api: mockApi() });
    expect(root().hasAttribute("data-theme")).toBe(false);
    expect(screen.getByRole("button", { name: "system theme" }).getAttribute("aria-pressed")).toBe("true");
    const dark = screen.getByRole("button", { name: "dark theme" });
    await fireEvent.click(dark);
    expect(root().getAttribute("data-theme")).toBe("dark");
    expect(dark.getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(screen.getByRole("button", { name: "light theme" }));
    expect(root().getAttribute("data-theme")).toBe("light");
    await fireEvent.click(screen.getByRole("button", { name: "system theme" }));
    expect(root().hasAttribute("data-theme")).toBe(false);
  });
});
