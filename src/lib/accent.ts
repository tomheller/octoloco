// Custom accent: one picked colour, the rest of the accent family derived.
// Works in OKLCH so lightness stays predictable across hues, then nudges
// lightness until each text pair keeps the 4.5:1 contrast the design requires
// (contrast.test.ts). Only the accent tokens change; status colours, surfaces
// and text stay as design/tokens.css defines them.

export const ACCENT_KEY = "octoloco.accent";

/** Neutral surfaces the derived text must stay readable on (tokens.css). */
const SURFACE = { light: "#FFFFFF", dark: "#17171B" } as const;
const BG = { light: "#F6F5F1", dark: "#0F0F12" } as const;

type Lch = { l: number; c: number; h: number };

const clamp01 = (x: number) => Math.min(1, Math.max(0, x));

function toLinear(c: number) {
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}
function fromLinear(c: number) {
  return c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
}

export function isHex(v: unknown): v is string {
  return typeof v === "string" && /^#[0-9a-fA-F]{6}$/.test(v);
}

function hexToRgb(hex: string): [number, number, number] {
  return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as [number, number, number];
}

function rgbToHex(rgb: [number, number, number]): string {
  return "#" + rgb.map((c) => Math.round(clamp01(c) * 255).toString(16).padStart(2, "0")).join("").toUpperCase();
}

function toLch(hex: string): Lch {
  const [r, g, b] = hexToRgb(hex).map(toLinear);
  const l_ = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m_ = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s_ = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const L = 0.2104542553 * l_ + 0.793617785 * m_ - 0.0040720468 * s_;
  const a = 1.9779984951 * l_ - 2.428592205 * m_ + 0.4505937099 * s_;
  const bb = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.808675766 * s_;
  return { l: L, c: Math.hypot(a, bb), h: ((Math.atan2(bb, a) * 180) / Math.PI + 360) % 360 };
}

function lchToRgb({ l, c, h }: Lch): [number, number, number] | null {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const lin = [
    4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
    -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
    -0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_,
  ];
  if (lin.some((v) => v < -0.0005 || v > 1.0005)) return null;
  return lin.map((v) => fromLinear(clamp01(v))) as [number, number, number];
}

/** The colour at this lightness and hue with the most chroma (up to `c`) that fits sRGB. */
function make(l: number, c: number, h: number): string {
  for (let k = 0; k < 40; k++) {
    const rgb = lchToRgb({ l, c: c * (1 - k / 40), h });
    if (rgb) return rgbToHex(rgb);
  }
  return rgbToHex(lchToRgb({ l, c: 0, h }) ?? [l, l, l]);
}

function lum(hex: string): number {
  const [r, g, b] = hexToRgb(hex).map(toLinear);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** Steps lightness (down for `dir` -1, up for +1) until `ok` holds. */
function settle(l: number, dir: 1 | -1, make1: (l: number) => string, ok: (hex: string) => boolean): string {
  let x = l;
  for (let i = 0; i < 80; i++) {
    const hex = make1(x);
    if (ok(hex)) return hex;
    x = clamp01(x + dir * 0.01);
  }
  return make1(x);
}

export interface AccentTokens {
  "--primary": string;
  "--on-primary": string;
  "--needs": string;
  "--needs-bg": string;
  "--needs-fg": string;
  "--sel": string;
}

/** The accent tokens for a picked colour, for the light and the dark theme. */
export function deriveAccent(hex: string): { light: AccentTokens; dark: AccentTokens } {
  const { l, c, h } = toLch(isHex(hex) ? hex : "#3D3DE8");
  // Greys carry no hue; keep them neutral rather than tinting by noise.
  const chroma = c < 0.02 ? 0 : c;

  // Light: a strong accent that carries white text, pale tints, a dark text shade.
  const lp = Math.min(Math.max(l, 0.38), 0.6);
  const primaryL = settle(lp, -1, (x) => make(x, chroma, h), (p) => contrast("#FFFFFF", p) >= 4.5);
  const needsBgL = make(0.96, Math.min(chroma, 0.035), h);
  const needsFgL = settle(0.5, -1, (x) => make(x, Math.min(chroma, 0.2), h), (f) => [needsBgL, SURFACE.light, BG.light].every((b) => contrast(f, b) >= 4.5));
  const light: AccentTokens = {
    "--primary": primaryL,
    "--on-primary": "#FFFFFF",
    "--needs": primaryL,
    "--needs-bg": needsBgL,
    "--needs-fg": needsFgL,
    "--sel": make(0.95, Math.min(chroma, 0.03), h),
  };

  // Dark: a lighter accent carrying near-black text, deep tints, a light text shade.
  const primaryD = make(0.78, Math.min(chroma, 0.15), h);
  const onPrimaryD = settle(0.2, -1, (x) => make(x, Math.min(chroma, 0.05), h), (o) => contrast(o, primaryD) >= 4.5);
  const needsBgD = make(0.27, Math.min(chroma * 0.4, 0.06), h);
  const needsFgD = settle(0.82, 1, (x) => make(x, Math.min(chroma, 0.1), h), (f) => [needsBgD, SURFACE.dark, BG.dark].every((b) => contrast(f, b) >= 4.5));
  const dark: AccentTokens = {
    "--primary": primaryD,
    "--on-primary": onPrimaryD,
    "--needs": primaryD,
    "--needs-bg": needsBgD,
    "--needs-fg": needsFgD,
    "--sel": make(0.27, Math.min(chroma * 0.4, 0.06), h),
  };
  return { light, dark };
}

const block = (t: AccentTokens) => Object.entries(t).map(([k, v]) => `${k}: ${v};`).join(" ");

/** CSS that overrides the accent tokens, mirroring the selectors tokens.css uses. */
export function accentCss(hex: string): string {
  const { light, dark } = deriveAccent(hex);
  return [
    `:root { ${block(light)} }`,
    `@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) { ${block(dark)} } }`,
    `:root[data-theme="dark"] { ${block(dark)} }`,
  ].join("\n");
}

export const ACCENT_PRESETS: ReadonlyArray<{ name: string; hex: string }> = [
  { name: "Ultramarine", hex: "#3D3DE8" },
  { name: "Blue", hex: "#2563EB" },
  { name: "Teal", hex: "#0F766E" },
  { name: "Green", hex: "#15803D" },
  { name: "Orange", hex: "#C2410C" },
  { name: "Rose", hex: "#BE185D" },
  { name: "Violet", hex: "#7C3AED" },
];

export const DEFAULT_ACCENT = ACCENT_PRESETS[0].hex;

function defaultStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** The saved accent, or null for the built-in indigo. */
export function loadAccent(storage: Storage | null = defaultStorage()): string | null {
  try {
    const v = storage?.getItem(ACCENT_KEY);
    return isHex(v) ? v.toUpperCase() : null;
  } catch {
    return null;
  }
}

const STYLE_ID = "octoloco-accent";

/** Applies an accent (null removes it) by writing one <style> element. */
export function applyAccent(hex: string | null, doc: Document = document): void {
  doc.getElementById(STYLE_ID)?.remove();
  if (!hex || !isHex(hex) || hex.toUpperCase() === DEFAULT_ACCENT) return;
  const el = doc.createElement("style");
  el.id = STYLE_ID;
  el.textContent = accentCss(hex);
  doc.head.appendChild(el);
}

/** Applies and saves an accent; null resets to the built-in one. */
export function setAccent(hex: string | null, storage: Storage | null = defaultStorage(), doc: Document = document): boolean {
  if (hex !== null && !isHex(hex)) return false;
  applyAccent(hex, doc);
  try {
    if (hex === null) storage?.removeItem(ACCENT_KEY);
    else storage?.setItem(ACCENT_KEY, hex.toUpperCase());
  } catch {
    // Storage blocked: the accent still applies this session.
  }
  return true;
}
