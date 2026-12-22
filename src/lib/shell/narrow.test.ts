// U40: the layout stays usable down to a 900 px wide window.
// jsdom has no layout engine, so the width budget is computed from the styles
// themselves (design tokens and the Inbox media block) and the DOM is checked
// at a 900 px window for the list and the detail pane.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { inboxRow } from "../inbox/fixtures";
import { mockApi } from "./mockApi";

const ROOT = resolve(process.cwd());
const read = (f: string) => readFileSync(resolve(ROOT, f), "utf8");
const WIDTH = 900;

const tokens = read("design/tokens.css");
const token = (name: string) => Number(new RegExp(`${name}:\\s*(\\d+)px`).exec(tokens)?.[1]);
const inbox = read("src/lib/inbox/Inbox.svelte");
const media = /@media \(max-width: (\d+)px\) \{([\s\S]*?)\n  \}\n  \.sr/.exec(inbox);
const rule = (css: string, sel: string) => new RegExp(`${sel.replace(/\./g, "\\.")}\\s*\\{([^}]*)\\}`).exec(css)?.[1] ?? "";
const px = (decl: string, prop: string) => Number(new RegExp(`${prop}:\\s*(?:var\\(--s-\\d\\)\\s+)?(?:minmax\\(0, 1fr\\)\\s+minmax\\()?(\\d+)px`).exec(decl)?.[1]);

afterEach(() => {
  Object.defineProperty(window, "innerWidth", { configurable: true, value: 1024 });
});

describe("U40: 900 px window", () => {
  it("clause 1: a narrow-width rule exists and covers a 900 px window", () => {
    expect(media).not.toBeNull();
    expect(Number(media![1])).toBeGreaterThanOrEqual(WIDTH);
  });

  it("clause 1: the row's fixed columns fit the list column, so no horizontal scroll", () => {
    const block = media![2];
    const main = WIDTH - token("--sidebar-w");
    const detail = px(rule(block, ".inbox"), "grid-template-columns");
    const list = main - Math.max(detail, Math.round((main * Number(/(\d+)%\)/.exec(rule(block, ".inbox"))?.[1])) / 100));
    expect(list).toBeGreaterThan(0);
    // pane padding is var(--s-4) each side; row padding var(--s-3) each side.
    const content = list - 2 * token("--s-4") - 2 * token("--s-3");
    // The reason chip sits under the title now, so the row has no fixed chip column.
    const chip = 0;
    const gaps = token("--s-2");
    const metaBudget = 110; // CI glyph, review glyph and age, with the diff size hidden
    expect(block).toMatch(/\.add,\s*\.del\s*\{\s*display:\s*none/);
    expect(chip + gaps + metaBudget).toBeLessThan(content);
    expect(read("src/lib/inbox/VirtualList.svelte")).toMatch(/overflow-x:\s*hidden/);
  });

  it("clause 2: the detail column keeps a usable width and the shell never drops it", () => {
    const main = WIDTH - token("--sidebar-w");
    const detail = px(rule(media![2], ".inbox"), "grid-template-columns");
    expect(detail).toBeGreaterThanOrEqual(240);
    expect(detail).toBeLessThan(main);
    expect(rule(read("src/lib/shell/Shell.svelte"), ".main")).toMatch(/min-width:\s*0/);
    expect(read("src/lib/shell/Shell.svelte")).not.toMatch(/display:\s*none/);
  });

  it("clause 2: at 900 px the list and the detail pane are both in the page", async () => {
    Object.defineProperty(window, "innerWidth", { configurable: true, value: WIDTH });
    const api = mockApi();
    const row = inboxRow({ node_id: "PR_N", title: "Narrow PR" });
    api.inbox = { rows: { NeedsMe: [row] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    render(App, { api });
    await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
    expect(screen.getByTestId("detail-slot")).toBeTruthy();
    expect(screen.getByRole("listbox", { name: "Inbox" })).toBeTruthy();
  });
});
