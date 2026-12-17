import { readFileSync } from "node:fs";
import { beforeEach, describe, expect, it } from "vitest";
import { ACCENT_KEY, ACCENT_PRESETS, accentCss, applyAccent, contrast, deriveAccent, isHex, loadAccent, setAccent } from "./accent";

const css = readFileSync("design/tokens.css", "utf8");
const hexes = (block: string) => Object.fromEntries([...block.matchAll(/(--[a-z0-9-]+):\s*(#[0-9A-Fa-f]{6})/g)].map((m) => [m[1], m[2]]));
const lightNeutrals = hexes(css.split(":root {")[1].split("/* Dark values")[0]);
const darkNeutrals = { ...lightNeutrals, ...hexes(css.split(':root[data-theme="dark"] {')[1].split("}")[0]) };

const swatches = [
  ...ACCENT_PRESETS.map((p) => p.hex),
  ...Array.from({ length: 36 }, (_, i) => `#${[0, 1, 2].map((k) => Math.round(127 + 127 * Math.sin((i * 10 * Math.PI) / 180 + (k * 2 * Math.PI) / 3)).toString(16).padStart(2, "0")).join("")}`),
  "#000000", "#FFFFFF", "#808080", "#FFFF00", "#00FFFF", "#FF0000", "#0000FF", "#111111", "#EEEEEE",
];

describe.each(swatches)("derived accent for %s", (hex) => {
  const d = deriveAccent(hex);
  it.each([["light", d.light, lightNeutrals], ["dark", d.dark, darkNeutrals]] as const)("keeps 4.5:1 text pairs in %s", (_n, t, n) => {
    expect(contrast(t["--on-primary"], t["--primary"])).toBeGreaterThanOrEqual(4.5);
    expect(contrast(t["--needs-fg"], t["--needs-bg"])).toBeGreaterThanOrEqual(4.5);
    expect(contrast(t["--needs-fg"], n["--surface"])).toBeGreaterThanOrEqual(4.5);
    expect(contrast(t["--needs-fg"], n["--bg"])).toBeGreaterThanOrEqual(4.5);
    for (const k of ["--text", "--text-2", "--muted"]) expect(contrast(n[k], t["--sel"])).toBeGreaterThanOrEqual(4.5);
  });
});

describe("accent css and storage", () => {
  beforeEach(() => {
    document.getElementById("octoloco-accent")?.remove();
    localStorage.clear();
  });

  it("only overrides the accent family, in the selectors tokens.css uses", () => {
    const out = accentCss("#0F766E");
    expect(out).toContain(':root[data-theme="dark"]');
    expect(out).toContain('prefers-color-scheme: dark');
    const names = new Set([...out.matchAll(/(--[a-z-]+):/g)].map((m) => m[1]));
    expect([...names].sort()).toEqual(["--needs", "--needs-bg", "--needs-fg", "--on-primary", "--primary", "--sel"]);
    expect(out).not.toMatch(/rgb\(/);
  });

  it("applies one style element, replaces it on change and removes it on reset", () => {
    applyAccent("#0F766E");
    applyAccent("#BE185D");
    expect(document.querySelectorAll("#octoloco-accent")).toHaveLength(1);
    expect(document.getElementById("octoloco-accent")!.textContent).toContain("--primary");
    applyAccent(null);
    expect(document.getElementById("octoloco-accent")).toBeNull();
  });

  it("the built-in indigo adds nothing", () => {
    applyAccent("#4F46E5");
    expect(document.getElementById("octoloco-accent")).toBeNull();
  });

  it("saves, loads and resets; refuses a bad value", () => {
    expect(setAccent("#be185d")).toBe(true);
    expect(localStorage.getItem(ACCENT_KEY)).toBe("#BE185D");
    expect(loadAccent()).toBe("#BE185D");
    expect(setAccent("red")).toBe(false);
    expect(setAccent(null)).toBe(true);
    expect(loadAccent()).toBeNull();
    expect(isHex("#12345")).toBe(false);
  });

  it("ignores a corrupt saved value", () => {
    localStorage.setItem(ACCENT_KEY, "javascript:alert(1)");
    expect(loadAccent()).toBeNull();
  });
});
