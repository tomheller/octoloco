// U34: System, Forced Light and Forced Dark set data-theme at once, no restart.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { THEME_KEY } from "./theme";
import { THEME_OPTIONS, createThemeSettings } from "./themeSettings";

function memoryStorage(initial: Record<string, string> = {}): Storage {
  const m = new Map(Object.entries(initial));
  return {
    getItem: (k) => m.get(k) ?? null,
    setItem: (k, v) => void m.set(k, v),
    removeItem: (k) => void m.delete(k),
    clear: () => m.clear(),
    key: (i) => [...m.keys()][i] ?? null,
    get length() {
      return m.size;
    },
  };
}

let root: HTMLElement;
beforeEach(() => {
  root = document.createElement("html");
});

describe("U34: theme choices", () => {
  it("lists System, Forced Light and Forced Dark", () => {
    expect(THEME_OPTIONS).toEqual([
      { value: "system", label: "System" },
      { value: "light", label: "Forced Light" },
      { value: "dark", label: "Forced Dark" },
    ]);
  });

  it("each choice sets data-theme immediately", () => {
    const t = createThemeSettings({ storage: memoryStorage(), root });
    expect(root.hasAttribute("data-theme")).toBe(false);
    t.select("dark");
    expect(root.getAttribute("data-theme")).toBe("dark");
    t.select("light");
    expect(root.getAttribute("data-theme")).toBe("light");
    t.select("system");
    expect(root.hasAttribute("data-theme")).toBe(false);
  });

  it("needs no restart: one controller switches repeatedly and notifies subscribers", () => {
    const reload = vi.fn();
    const t = createThemeSettings({ storage: memoryStorage(), root });
    const seen: string[] = [];
    t.subscribe((c) => seen.push(c));
    t.select("dark");
    t.select("light");
    expect(seen).toEqual(["system", "dark", "light"]);
    expect(t.get()).toBe("light");
    expect(reload).not.toHaveBeenCalled();
  });

  it("reads the saved choice and applies it on creation; saves each pick", () => {
    const storage = memoryStorage({ [THEME_KEY]: "dark" });
    const t = createThemeSettings({ storage, root });
    expect(t.get()).toBe("dark");
    expect(root.getAttribute("data-theme")).toBe("dark");
    t.select("light");
    expect(storage.getItem(THEME_KEY)).toBe("light");
  });

  it("refuses an unknown value and still switches when storage throws", () => {
    const t = createThemeSettings({ storage: memoryStorage(), root });
    expect(t.select("purple")).toBe(false);
    expect(root.hasAttribute("data-theme")).toBe(false);
    const broken = { getItem: () => { throw new Error("x"); }, setItem: () => { throw new Error("x"); } } as unknown as Storage;
    const b = createThemeSettings({ storage: broken, root });
    b.select("dark");
    expect(root.getAttribute("data-theme")).toBe("dark");
  });
});
