// DESIGN.md: text is at least 4.5:1 everywhere, in light and in dark.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync("design/tokens.css", "utf8");
const hexes = (block: string) => Object.fromEntries([...block.matchAll(/(--[a-z0-9-]+):\s*(#[0-9A-Fa-f]{6})/g)].map((m) => [m[1], m[2]]));
const light = hexes(css.split(":root {")[1].split("/* Dark values")[0]);
const dark = { ...light, ...hexes(css.split(':root[data-theme="dark"] {')[1].split("}")[0]) };

function lum(h: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const ratio = (a: string, b: string) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

const PAIRS: [string, string][] = [
  ["--text", "--bg"], ["--text", "--surface"], ["--text-2", "--bg"], ["--text-2", "--surface"],
  ["--muted", "--bg"], ["--muted", "--surface"], ["--muted", "--rail"], ["--muted", "--sel"], ["--muted", "--hover"],
  ["--needs-fg", "--needs-bg"], ["--attn-fg", "--attn-bg"], ["--fail-fg", "--fail-bg"], ["--ok-fg", "--ok-bg"],
  ["--wait-fg", "--wait-bg"], ["--neutral-fg", "--neutral-bg"], ["--bot-fg", "--bot-bg"], ["--on-primary", "--primary"],
  ["--needs-fg", "--surface"], ["--ok-fg", "--surface"], ["--fail-fg", "--surface"], ["--wait-fg", "--surface"], ["--attn-fg", "--surface"],
  ["--text-2", "--kbd"], ["--fail-fg", "--bg"], ["--ok-fg", "--bg"], ["--wait-fg", "--bg"],
];

describe.each([["light", light], ["dark", dark]] as const)("%s theme contrast", (_n, t) => {
  it.each(PAIRS)("%s on %s is at least 4.5:1", (fg, bg) => {
    expect(ratio(t[fg], t[bg])).toBeGreaterThanOrEqual(4.5);
  });
});
