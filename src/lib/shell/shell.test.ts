// U3 / U19 / U20 (#40): the app shell, its live status, and token-only styling.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import App from "../../App.svelte";
import Shell from "./Shell.svelte";
import { GH_OK, mockApi } from "./mockApi";
import { statusBar } from "../status/bar";
import { statusPill } from "../status/pill";
import { tauriApi, toCode } from "../api";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
// vitest runs from the repo root (where package.json lives).
const ROOT = resolve(process.cwd());
const SRC = join(ROOT, "src");

const pill = () => screen.getByTestId("sync-pill");
const setOnline = (v: boolean) => {
  Object.defineProperty(navigator, "onLine", { configurable: true, get: () => v });
  window.dispatchEvent(new Event(v ? "online" : "offline"));
};

afterEach(() => {
  Object.defineProperty(navigator, "onLine", { configurable: true, get: () => true });
});

// --- U3 clause 1 (#40): title bar, sidebar, main slot and status bar ---
describe("U3 clause 1 (#40): shell anatomy", () => {
  it("renders title bar, sidebar, main slot and status bar landmarks", async () => {
    render(App, { api: mockApi(), formatTime: utc });
    const header = screen.getByRole("banner");
    const nav = screen.getByRole("navigation", { name: "Primary" });
    const main = screen.getByRole("main");
    const footer = screen.getByRole("contentinfo");
    // Order: title bar, then sidebar + main, then status bar.
    expect(header.compareDocumentPosition(nav) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(nav.compareDocumentPosition(main) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(main.compareDocumentPosition(footer) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    // Title bar: search placeholder, sync pill, theme and account.
    const t = within(header);
    expect(t.getByRole("searchbox", { name: "Search pull requests" }).getAttribute("placeholder")).toMatch(/Search/);
    expect(t.getByTestId("sync-pill")).toBeTruthy();
    expect(t.getByRole("group", { name: "Theme" })).toBeTruthy();
    await waitFor(() => expect(t.getByLabelText("Signed in as tosca").textContent).toBe("TO"));
  });

  it("sidebar has the DESIGN.md entries and a live gh status entry", async () => {
    render(App, { api: mockApi(), formatTime: utc });
    const nav = within(screen.getByRole("navigation", { name: "Primary" }));
    for (const label of ["Inbox", "Pinned", "Snoozed", "Waiting", "Done", "Settings"]) {
      expect(nav.getByRole("link", { name: new RegExp(`^${label}`) })).toBeTruthy();
    }
    expect(nav.getByText("Orgs")).toBeTruthy();
    expect(nav.getByTestId("gh-status").textContent).toBe("gh · checking…");
    await waitFor(() => expect(nav.getByTestId("gh-status").textContent).toBe("gh · tosca · authenticated"));
  });

  it("the main slot renders whatever content is passed in", () => {
    const children = createRawSnippet(() => ({ render: () => "<p data-testid='slotted'>hello slot</p>" }));
    render(Shell, {
      pill: { kind: "synced", label: "Synced", tone: "neutral", icon: "cc" },
      facts: { lastSynced: null, rate: null, errors: [] },
      gh: { label: "gh · checking…", tone: "wait" },
      theme: "system",
      onTheme: () => {},
      children,
    });
    expect(within(screen.getByRole("main")).getByTestId("slotted").textContent).toBe("hello slot");
  });

  it("status bar shows last synced, rate limit and typed errors only", async () => {
    const api = mockApi({ ok: GH_OK }, [
      { scope: "sync", last_started: "2026-11-18T14:02:00Z", last_success: "2026-11-18T14:02:00Z", last_error: null },
      { scope: "discovery:tosca", last_started: null, last_success: "2026-11-18T13:00:00Z", last_error: { Code: "Forbidden" } },
      { scope: "detail", last_started: null, last_success: null, last_error: "Unknown" },
    ]);
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(screen.getByTestId("last-synced").textContent?.trim()).toBe("Last synced 14:02"));
    expect(screen.getByTestId("rate").textContent?.trim()).toBe("API 4,812 / 5,000");
    expect(screen.getByTestId("errors").textContent?.trim()).toBe("2 errors: Forbidden, Unknown");
  });

  it("statusBar facts degrade safely on hostile input", () => {
    expect(statusBar(null)).toEqual({ lastSynced: null, rate: null, errors: [] });
    const f = statusBar({
      gh: { ok: { rate_limits: [{ remaining: NaN, limit: 5 }, { remaining: 9, limit: 0 }, { remaining: 99, limit: 10 }] } },
      scopes: [{ last_success: "nope", last_error: { Code: "rm -rf" } }],
      events: [{ type: "done", payload: { ok: false, error: "<b>raw</b>" } }],
    });
    expect(f).toEqual({ lastSynced: null, rate: { remaining: 10, limit: 10 }, errors: [] });
  });
});

// --- U3 clause 2 (#40): the pill in the shell follows the backend ---
describe("U3 clause 2 (#40): live pill in the title bar", () => {
  it("goes Synced -> Syncing n/N -> Synced as events arrive, and refetches on done", async () => {
    const api = mockApi();
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(pill().textContent).toBe("Synced"));
    expect(api.calls.syncStatus).toBe(1);

    api.emitProgress({ org: "acme", done: 1, total: 3, prs: 2, failed: 0, error: null });
    await waitFor(() => expect(pill().textContent).toBe("Syncing 1/3"));
    expect(pill().dataset.kind).toBe("syncing");

    api.emitDone({ ok: true, started_at: "2026-11-18T14:00:00Z", finished_at: "2026-11-18T14:01:00Z", error: null, orgs: [] });
    await waitFor(() => expect(pill().textContent).toBe("Synced"));
    await waitFor(() => expect(api.calls.syncStatus).toBe(2));
  });

  it("shows Offline over cached data when the OS goes offline, and recovers", async () => {
    const api = mockApi({ ok: GH_OK }, [
      { scope: "sync", last_started: null, last_success: "2026-11-18T14:02:00Z", last_error: null },
    ]);
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(pill().textContent).toBe("Synced"));
    setOnline(false);
    await waitFor(() => expect(pill().textContent).toBe("Offline (cached 14:02)"));
    // The main slot (cached data) stays rendered.
    expect(within(screen.getByRole("main")).getByRole("heading", { name: "Inbox" })).toBeTruthy();
    setOnline(true);
    await waitFor(() => expect(pill().textContent).toBe("Synced"));
  });

  it("shows gh not authenticated from the gh error code, never raw text", async () => {
    const api = mockApi({ error: "NotAuthenticated" });
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(pill().textContent).toBe("gh not authenticated"));
    expect(screen.getByTestId("gh-status").textContent).toBe("gh · not authenticated");
  });

  it("shows Rate-limited with the reset time", async () => {
    const reset = Math.floor(Date.now() / 1000) + 3600;
    const api = mockApi({ ok: { ...GH_OK, rate_limits: [{ resource: "graphql", remaining: 0, limit: 5000, reset }] } });
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(pill().textContent).toBe(`Rate-limited (resets ${utc(reset * 1000)})`));
    expect(screen.getByTestId("rate").textContent?.trim()).toBe("API 0 / 5,000");
  });

  it("the api wrapper turns thrown backend text into typed codes", async () => {
    expect(toCode("NotAuthenticated", ["NotAuthenticated"] as const)).toBe("NotAuthenticated");
    expect(toCode("error: ghp_SECRET leaked", ["NotAuthenticated"] as const)).toBe("Unknown");
    expect(toCode(new Error("boom"), ["NotAuthenticated"] as const)).toBe("Unknown");
    // No Tauri runtime in jsdom: the real wrapper fails closed with a code.
    expect(await tauriApi.checkGh()).toEqual({ error: "Unknown" });
  });

  it("a backend that rejects with raw text never puts it on screen", async () => {
    const api = mockApi();
    api.checkGh = async () => ({ error: "Unknown" });
    api.syncStatus = async () => {
      throw new Error("SQLITE_CORRUPT /home/tom/secret.db");
    };
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(screen.getByTestId("gh-status").textContent).toBe("gh · status unavailable"));
    expect(document.body.textContent).not.toContain("SQLITE");
    expect(document.body.textContent).not.toContain("secret");
    expect(pill().textContent).toBe("Synced");
  });
});

// --- U3 clause 1 (#40): styled only from design token variables ---
// #51: every CSS named colour (CSS Color 4 <named-color>, all 148) and every
// system colour (current and deprecated), not a short list.
const NAMED_COLOURS = [
  "aliceblue", "antiquewhite", "aqua", "aquamarine", "azure", "beige", "bisque", "black", "blanchedalmond", "blue",
  "blueviolet", "brown", "burlywood", "cadetblue", "chartreuse", "chocolate", "coral", "cornflowerblue", "cornsilk",
  "crimson", "cyan", "darkblue", "darkcyan", "darkgoldenrod", "darkgray", "darkgreen", "darkgrey", "darkkhaki",
  "darkmagenta", "darkolivegreen", "darkorange", "darkorchid", "darkred", "darksalmon", "darkseagreen", "darkslateblue",
  "darkslategray", "darkslategrey", "darkturquoise", "darkviolet", "deeppink", "deepskyblue", "dimgray", "dimgrey",
  "dodgerblue", "firebrick", "floralwhite", "forestgreen", "fuchsia", "gainsboro", "ghostwhite", "gold", "goldenrod",
  "gray", "green", "greenyellow", "grey", "honeydew", "hotpink", "indianred", "indigo", "ivory", "khaki", "lavender",
  "lavenderblush", "lawngreen", "lemonchiffon", "lightblue", "lightcoral", "lightcyan", "lightgoldenrodyellow",
  "lightgray", "lightgreen", "lightgrey", "lightpink", "lightsalmon", "lightseagreen", "lightskyblue",
  "lightslategray", "lightslategrey", "lightsteelblue", "lightyellow", "lime", "limegreen", "linen", "magenta",
  "maroon", "mediumaquamarine", "mediumblue", "mediumorchid", "mediumpurple", "mediumseagreen", "mediumslateblue",
  "mediumspringgreen", "mediumturquoise", "mediumvioletred", "midnightblue", "mintcream", "mistyrose", "moccasin",
  "navajowhite", "navy", "oldlace", "olive", "olivedrab", "orange", "orangered", "orchid", "palegoldenrod",
  "palegreen", "paleturquoise", "palevioletred", "papayawhip", "peachpuff", "peru", "pink", "plum", "powderblue",
  "purple", "rebeccapurple", "red", "rosybrown", "royalblue", "saddlebrown", "salmon", "sandybrown", "seagreen",
  "seashell", "sienna", "silver", "skyblue", "slateblue", "slategray", "slategrey", "snow", "springgreen",
  "steelblue", "tan", "teal", "thistle", "tomato", "turquoise", "violet", "wheat", "white", "whitesmoke", "yellow",
  "yellowgreen",
] as const;

const SYSTEM_COLOURS = [
  // CSS Color 4 system colours.
  "AccentColor", "AccentColorText", "ActiveText", "ButtonBorder", "ButtonFace", "ButtonText", "Canvas", "CanvasText",
  "Field", "FieldText", "GrayText", "Highlight", "HighlightText", "LinkText", "Mark", "MarkText", "SelectedItem",
  "SelectedItemText", "VisitedText",
  // Deprecated system colours, still accepted by browsers.
  "ActiveBorder", "ActiveCaption", "AppWorkspace", "Background", "ButtonHighlight", "ButtonShadow", "CaptionText",
  "InactiveBorder", "InactiveCaption", "InactiveCaptionText", "InfoBackground", "InfoText", "Menu", "MenuText",
  "Scrollbar", "ThreeDDarkShadow", "ThreeDFace", "ThreeDHighlight", "ThreeDLightShadow", "ThreeDShadow", "Window",
  "WindowFrame", "WindowText",
] as const;

// Longest first so "darkslategray" wins over "gray"; a name only counts as
// a whole keyword, never as part of a token name like var(--needs-bg).
const COLOUR_WORDS = [...NAMED_COLOURS, ...SYSTEM_COLOURS].sort((a, b) => b.length - a.length).join("|");
const KEYWORD = `(?<![\\w-])(${COLOUR_WORDS})(?![\\w-])`;

// Properties whose value may carry a colour (custom properties included).
const COLOUR_PROPS =
  "color|background(?:-[a-z]+)*|border(?:-[a-z]+)*|outline(?:-color)?|fill|stroke|box-shadow|text-shadow|caret-color|accent-color|text-decoration(?:-color)?|text-emphasis(?:-color)?|column-rule(?:-color)?|scrollbar-color|flood-color|lighting-color|stop-color|--[\\w-]+";

/** Returns the hard-coded colours found in CSS or markup text. */
function findHardCodedColours(text: string): string[] {
  const noComments = text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/<!--[\s\S]*?-->/g, "");
  const found: string[] = [];
  for (const m of noComments.matchAll(/#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b/g)) {
    // Ignore in-page anchors like href="#/" or "#inbox" — they are not hex-only.
    found.push(m[0]);
  }
  for (const m of noComments.matchAll(/\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color|color-mix|light-dark)\s*\(/gi)) found.push(m[0]);
  // A colour property's value, up to the end of the declaration.
  const decl = new RegExp(`(?:^|[;{\\s"'])(?:${COLOUR_PROPS})\\s*:\\s*([^;}"']*)`, "gi");
  const keyword = new RegExp(KEYWORD, "gi");
  for (const m of noComments.matchAll(decl)) {
    for (const k of m[1].matchAll(keyword)) found.push(k[1]);
  }
  const attr = new RegExp(`\\b(?:fill|stroke|color|stop-color|flood-color|lighting-color|bgcolor)\\s*=\\s*["']\\s*(${COLOUR_WORDS}|#[0-9a-fA-F]{3,8})\\s*["']`, "gi");
  for (const m of noComments.matchAll(attr)) found.push(m[1]);
  return found;
}

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}
const styled = walk(SRC).filter((f) => /\.(svelte|css)$/.test(f));
const tokensCss = readFileSync(join(ROOT, "design/tokens.css"), "utf8");
const definedTokens = new Set([...tokensCss.matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1]));

describe("U3 clause 1 (#40): token-only styling (U20)", () => {
  it("finds styled source files to scan", () => {
    expect(styled.map((f) => relative(ROOT, f))).toEqual(
      expect.arrayContaining(["src/App.svelte", "src/lib/shell/TitleBar.svelte", "src/lib/shell/Sidebar.svelte", "src/lib/shell/StatusBar.svelte", "src/app.css"]),
    );
  });

  it.each(styled.map((f) => [relative(ROOT, f), f]))("%s has no hard-coded colours", (_rel, file) => {
    expect(findHardCodedColours(readFileSync(file, "utf8"))).toEqual([]);
  });

  it.each(styled.map((f) => [relative(ROOT, f), f]))("%s only uses variables defined in design/tokens.css", (_rel, file) => {
    const used = [...readFileSync(file, "utf8").matchAll(/var\(\s*(--[\w-]+)/g)].map((m) => m[1]);
    expect(used.filter((v) => !definedTokens.has(v))).toEqual([]);
  });

  it("the scanner catches every kind of hard-coded colour (no false pass)", () => {
    const bad = [
      ".a { color: #fff; }",
      ".a { background: #1A1C1F; }",
      ".a { border: 1px solid #12345678; }",
      ".a { color: rgb(0 0 0); }",
      ".a { box-shadow: 0 0 1px rgba(0,0,0,.2); }",
      ".a { color: hsl(10 20% 30%); }",
      ".a { background-color: white; }",
      ".a { border-top: 1px solid red; }",
      '<span style="color: black">x</span>',
      '<path fill="#000" />',
      '<path stroke="navy" />',
      ".a { color: oklch(70% 0.1 200); }",
    ];
    for (const css of bad) expect(findHardCodedColours(css), css).not.toEqual([]);
    const good = [
      ".a { color: var(--text); background: var(--needs-bg); }",
      '.a { background: transparent; color: currentColor; } <a href="#/">x</a>',
      "/* #fff in a comment */ .a { color: var(--muted); }",
      '<svg stroke="currentColor" fill="none"></svg>',
      ".a { white-space: nowrap; }",
    ];
    for (const css of good) expect(findHardCodedColours(css), css).toEqual([]);
  });

  // #51: the list is complete, not a sample.
  it("U20 clause 1 (#51): knows all 148 CSS named colours and the system colours", () => {
    expect(new Set(NAMED_COLOURS).size).toBe(148);
    expect(NAMED_COLOURS).toEqual(expect.arrayContaining(["rebeccapurple", "lightgoldenrodyellow", "papayawhip", "darkslategrey"]));
    expect(SYSTEM_COLOURS).toEqual(expect.arrayContaining(["Canvas", "CanvasText", "AccentColor", "Mark", "GrayText", "WindowText"]));
  });

  it.each([...NAMED_COLOURS, ...SYSTEM_COLOURS])("U20 clause 1 (#51): the scanner rejects the colour keyword %s everywhere", (name) => {
    const places = [
      `.a { color: ${name}; }`,
      `.a { background: ${name}; }`,
      `.a { background-color: ${name.toUpperCase()}; }`,
      `.a { border: 1px solid ${name}; }`,
      `.a { border-left-color: ${name} }`,
      `.a { outline: 2px dashed ${name}; }`,
      `.a { box-shadow: 0 0 2px ${name}; }`,
      `.a { text-decoration: underline ${name}; }`,
      `.a { --x: ${name}; }`,
      `<span style="color:${name}">x</span>`,
      `<path fill="${name}" />`,
      `<path stroke='${name}' />`,
    ];
    for (const css of places) {
      expect(findHardCodedColours(css).map((c) => c.toLowerCase()), css).toEqual([name.toLowerCase()]);
    }
  });

  it("U20 clause 1 (#51): colour words inside token names, identifiers and other properties are not colours", () => {
    const good = [
      ".a { color: var(--text-2); background: var(--needs-bg); border-color: var(--border); }",
      ".a { white-space: nowrap; font-family: var(--font-sans); }",
      ".mark, .canvas, .menu { display: block; } .tan-row { color: inherit; }",
      ".a { background: var(--surface) url(icon.svg); outline: none; border: 0; }",
      ".a { color: inherit; background: currentColor; fill: none; stroke: currentcolor; } .b { color: transparent; }",
      '<mark class="highlight">Window menu</mark>',
    ];
    for (const css of good) expect(findHardCodedColours(css), css).toEqual([]);
  });

  it("the rendered shell carries no inline colours", async () => {
    render(App, { api: mockApi(), formatTime: utc });
    await waitFor(() => expect(pill().textContent).toBe("Synced"));
    const html = document.body.innerHTML.replace(/class="[^"]*"/g, "");
    expect(findHardCodedColours(html)).toEqual([]);
  });

  it("design/tokens.css is imported exactly once, from the entry point", () => {
    const importers = walk(SRC)
      .filter((f) => /\.(ts|svelte|css)$/.test(f) && !f.endsWith(".test.ts"))
      .filter((f) => /import\s+["'][^"']*design\/tokens\.css["']|@import[^;]*tokens\.css/.test(readFileSync(f, "utf8")));
    expect(importers.map((f) => relative(ROOT, f))).toEqual(["src/main.ts"]);
  });

  it("the pill's tone picks token classes, and the classes change with state", async () => {
    const api = mockApi();
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(pill().className).toContain("tone-neutral"));
    api.emitProgress({ org: "a", done: 0, total: 2, prs: 0, failed: 0, error: null });
    await waitFor(() => expect(pill().className).toContain("tone-needs"));
    const css = readFileSync(join(SRC, "lib/shell/TitleBar.svelte"), "utf8");
    for (const tone of ["neutral", "needs", "wait", "attn", "fail"]) {
      expect(css).toMatch(new RegExp(`\\.tone-${tone}\\s*\\{\\s*background:\\s*var\\(--${tone}-bg\\);\\s*color:\\s*var\\(--${tone}-fg\\);`));
    }
  });
});

// --- U19 (#51): if the pill logic fails, the title bar says so, never Synced ---
describe("U19 clause 3 (#51): a failed pill is an explicit attention state", () => {
  it("the title bar renders the attention pill with its token tone and warning icon", () => {
    const evil = {
      get gh(): never {
        throw new Error("boom");
      },
    };
    const p = statusPill(evil as never);
    render(Shell, {
      pill: p,
      facts: { lastSynced: null, rate: null, errors: [] },
      gh: { label: "gh · checking…", tone: "wait" },
      theme: "system",
      onTheme: () => {},
    });
    expect(pill().textContent).toBe("Sync status unavailable");
    expect(pill().textContent).not.toContain("Synced");
    expect(pill().dataset.kind).toBe("unavailable");
    expect(pill().className).toContain("tone-attn");
    expect(pill().querySelector("path")?.getAttribute("d")).toBeTruthy();
  });
});

describe("theme buttons do not disturb the shell", () => {
  it("clicking a theme keeps all four regions mounted", async () => {
    render(App, { api: mockApi() });
    await fireEvent.click(screen.getByRole("button", { name: "dark theme" }));
    expect(screen.getByRole("banner")).toBeTruthy();
    expect(screen.getByRole("contentinfo")).toBeTruthy();
    document.documentElement.removeAttribute("data-theme");
    localStorage.clear();
  });
});
