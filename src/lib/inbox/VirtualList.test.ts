// U4 (#72): VirtualList in jsdom. jsdom has no layout, so viewport and row
// heights are props, and scrolling is simulated by setting scrollTop on the
// viewport and dispatching a scroll event.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet, flushSync } from "svelte";
import { describe, expect, it } from "vitest";
import type { Bucket, InboxRow } from "../bindings";
import { inboxRow } from "./fixtures";
import { createKeymap } from "../keyboard/keymap";
import { inboxViewModel } from "./viewModel";
import VirtualList from "./VirtualList.svelte";
import { inboxItems, maxRendered, rowKey, type InboxItem, type VirtualItem } from "./virtual";

type Item = VirtualItem & { title: string };

const VH = 520;
const ROW = 52;
const OVERSCAN = 4;

function rows(n: number, prefix = "PR_"): Item[] {
  return Array.from({ length: n }, (_, i) => ({ key: `${prefix}${i}`, height: ROW, title: `${prefix}${i}` }));
}

const rowSnippet = createRawSnippet((item: () => Item) => ({
  render: () => `<span class="t">${item().title}</span>`,
}));

function mount(items: Item[], extra: Record<string, unknown> = {}) {
  const focusLog: (string | null)[] = [];
  const r = render(VirtualList<Item>, {
    items,
    viewportHeight: VH,
    overscan: OVERSCAN,
    label: "Inbox",
    row: rowSnippet,
    onfocuschange: (k: string | null) => focusLog.push(k),
    ...extra,
  });
  const list = screen.getByRole("listbox", { name: "Inbox" });
  return { ...r, list, focusLog };
}

const options = () => screen.queryAllByRole("option");
const keys = () => options().map((o) => o.dataset.key);

async function scrollTo(list: HTMLElement, y: number) {
  list.scrollTop = y;
  await fireEvent.scroll(list);
  flushSync();
}

function focusedOption(list: HTMLElement) {
  const id = list.getAttribute("aria-activedescendant");
  return id ? document.getElementById(id) : null;
}

/** The focused row lies fully inside [scrollTop, scrollTop + VH). */
function inView(list: HTMLElement, el: HTMLElement | null) {
  if (!el) return false;
  const top = parseFloat(el.style.top);
  const h = parseFloat(el.style.height);
  return top >= list.scrollTop && top + h <= list.scrollTop + VH;
}

// --- U4 clause 1 (#72): DOM row count bounded by a constant for 200 and 1000 rows ---
describe("U4 clause 1 (#72): only rows in and near the viewport are rendered", () => {
  const BOUND = maxRendered(VH, ROW, OVERSCAN); // 10 visible + 1 partial + 2*4 overscan = 19

  it("clause 1: 200 rows and 1000 rows render the same constant DOM row count at the top", () => {
    const counts: number[] = [];
    for (const n of [200, 1000]) {
      const { unmount } = mount(rows(n));
      counts.push(options().length);
      expect(keys()[0]).toBe("PR_0");
      unmount();
    }
    expect(counts[0]).toBe(counts[1]);
    expect(counts[0]).toBe(14); // rows 0..9 visible + 4 overscan below
    expect(counts[0]).toBeLessThanOrEqual(BOUND);
  });

  it("clause 1: mid-list and at the end, 200 and 1000 rows render the same bounded count", async () => {
    const counts: Record<number, number[]> = {};
    for (const n of [200, 1000]) {
      const { list, unmount } = mount(rows(n));
      counts[n] = [];
      for (const y of [ROW * 100 + 10, ROW * 150, 1e9, -40]) {
        await scrollTo(list, y);
        counts[n].push(options().length);
        expect(options().length).toBeLessThanOrEqual(BOUND);
      }
      // the spacer carries the full height so the scrollbar matches 200 / 1000 rows
      expect((list.firstElementChild as HTMLElement).style.height).toBe(`${n * ROW}px`);
      unmount();
    }
    expect(counts[200]).toEqual([19, 18, 14, 14]);
    expect(counts[1000]).toEqual(counts[200]);
  });

  it("clause 1: scrolling renders the rows under the viewport, at their absolute offsets, with stable keys", async () => {
    const { list } = mount(rows(1000));
    await scrollTo(list, ROW * 500);
    expect(keys()).toEqual(Array.from({ length: 18 }, (_, i) => `PR_${496 + i}`));
    const first = screen.getByText("PR_500").closest("[role=option]") as HTMLElement;
    expect(first.style.top).toBe(`${500 * ROW}px`);
    // scroll one row: overlapping rows keep their DOM nodes (keyed by node_id)
    await scrollTo(list, ROW * 501);
    expect(screen.getByText("PR_500").closest("[role=option]")).toBe(first);
    expect(keys()[0]).toBe("PR_497");
  });

  it("clause 1: options carry aria-setsize / aria-posinset over the whole list and stable ids", async () => {
    const { list } = mount(rows(1000));
    await scrollTo(list, ROW * 700);
    const o = screen.getByText("PR_700").closest("[role=option]") as HTMLElement;
    expect(o.getAttribute("aria-setsize")).toBe("1000");
    expect(o.getAttribute("aria-posinset")).toBe("701");
    expect(o.id).toMatch(/^vl-[0-9a-f]+$/);
  });

  it("clause 1: section headers are items too, not counted in setsize, and the DOM stays bounded", () => {
    const items: Item[] = [
      { key: "section:NeedsMe", height: 32, focusable: false, title: "Needs me" },
      ...rows(1000),
      { key: "section:Done", height: 32, focusable: false, title: "Done" },
    ];
    mount(items);
    expect(screen.getByText("Needs me").closest("[role=none]")).toBeTruthy();
    expect(options()[0].getAttribute("aria-setsize")).toBe("1000");
    expect(options()[0].getAttribute("aria-posinset")).toBe("1");
    expect(options().length).toBeLessThanOrEqual(BOUND);
  });

  it("clause 1: 0 rows renders an empty listbox", () => {
    const { list } = mount([]);
    expect(options()).toHaveLength(0);
    expect((list.firstElementChild as HTMLElement).style.height).toBe("0px");
  });
});

// --- U4 clause 2 (#72): focused row stays in view; selection stays on the same PR ---
describe("U4 clause 2 (#72): the focused row stays in view while scrolling and moving focus", () => {
  it("clause 2: moving focus past the bottom scrolls the focused row into view", async () => {
    const { list, component, focusLog } = mount(rows(1000), { focusedKey: "PR_0" });
    for (let i = 0; i < 25; i++) {
      component.moveFocusBy(1);
      flushSync();
      const f = focusedOption(list);
      expect(f?.dataset.key).toBe(`PR_${i + 1}`);
      expect(inView(list, f)).toBe(true);
    }
    expect(list.scrollTop).toBe(26 * ROW - VH);
    expect(focusLog.at(-1)).toBe("PR_25");
    component.moveFocusBy(-20);
    flushSync();
    expect(focusedOption(list)?.dataset.key).toBe("PR_5");
    expect(list.scrollTop).toBe(5 * ROW);
    expect(inView(list, focusedOption(list))).toBe(true);
  });

  it("clause 2: ArrowDown/End/Enter on the listbox move focus into view and select by node_id", async () => {
    let selected: string | null = null;
    const { list } = mount(rows(1000), { focusedKey: "PR_9", onselect: (k: string) => (selected = k) });
    await fireEvent.keyDown(list, { key: "ArrowDown" });
    flushSync();
    expect(focusedOption(list)?.dataset.key).toBe("PR_10");
    expect(inView(list, focusedOption(list))).toBe(true);
    await fireEvent.keyDown(list, { key: "End" });
    flushSync();
    expect(focusedOption(list)?.dataset.key).toBe("PR_999");
    expect(inView(list, focusedOption(list))).toBe(true);
    await fireEvent.keyDown(list, { key: "Enter" });
    expect(selected).toBe("PR_999");
  });

  it("clause 2: a focusedKey prop far below the viewport is scrolled into view", async () => {
    const { list, rerender } = mount(rows(1000), { focusedKey: "PR_0" });
    await rerender({ focusedKey: "PR_800" });
    flushSync();
    expect(focusedOption(list)?.dataset.key).toBe("PR_800");
    expect(inView(list, focusedOption(list))).toBe(true);
  });

  it("clause 2: scrolling away from the focused row moves focus to the nearest visible row", async () => {
    const { list, focusLog } = mount(rows(1000), { focusedKey: "PR_3" });
    await scrollTo(list, ROW * 300 + 7);
    flushSync();
    const f = focusedOption(list);
    expect(f?.dataset.key).toBe("PR_301"); // first fully visible row
    expect(inView(list, f)).toBe(true);
    expect(focusLog.at(-1)).toBe("PR_301");
    await scrollTo(list, ROW * 100);
    expect(focusedOption(list)?.dataset.key).toBe("PR_109"); // came from below: last fully visible row
    expect(inView(list, focusedOption(list))).toBe(true);
  });
});

describe("U4 clause 2 (#72): selection stays on the same PR (node_id) when rows change above it", () => {
  it("clause 2: rows added above keep aria-selected and focus on the same node_id, and keep it in view", async () => {
    const base = rows(200);
    const { list, rerender } = mount(base, { focusedKey: "PR_50", selectedId: "PR_50" });
    const before = focusedOption(list)!;
    const screenTop = parseFloat(before.style.top) - list.scrollTop;
    await rerender({ items: [...rows(7, "NEW_"), ...base] });
    flushSync();
    const sel = options().filter((o) => o.getAttribute("aria-selected") === "true");
    expect(sel.map((o) => o.dataset.key)).toEqual(["PR_50"]);
    const f = focusedOption(list)!;
    expect(f.dataset.key).toBe("PR_50");
    expect(f.dataset.index).toBe("57");
    expect(inView(list, f)).toBe(true);
    expect(parseFloat(f.style.top) - list.scrollTop).toBe(screenTop); // it did not jump on screen
  });

  it("clause 2: rows removed above keep selection and focus on the same node_id", async () => {
    const base = rows(200);
    const { list, rerender } = mount(base, { focusedKey: "PR_60", selectedId: "PR_60" });
    await rerender({ items: base.filter((_, i) => i < 10 || i >= 30) });
    flushSync();
    const sel = options().filter((o) => o.getAttribute("aria-selected") === "true");
    expect(sel.map((o) => o.dataset.key)).toEqual(["PR_60"]);
    expect(focusedOption(list)?.dataset.key).toBe("PR_60");
    expect(focusedOption(list)?.dataset.index).toBe("40");
    expect(inView(list, focusedOption(list))).toBe(true);
  });

  it("clause 2: clicking an option focuses and selects it by node_id", async () => {
    let selected: string | null = null;
    const { list } = mount(rows(200), { onselect: (k: string) => (selected = k) });
    await fireEvent.click(screen.getByText("PR_3"));
    expect(selected).toBe("PR_3");
    expect(focusedOption(list)?.dataset.key).toBe("PR_3");
  });
});

// ---------------------------------------------------------------------------
// A pinned PR shows in two sections (Pinned and its own bucket): see
// src-tauri/src/inbox/derive_tests.rs i1_c3. Rows are keyed per section;
// selection follows the PR (node_id), focus follows the row.

const HEADER = 32;

function inbox(rows: Partial<Record<Bucket, InboxRow[]>>): InboxItem[] {
  const vm = inboxViewModel({ tally: { needs_me: 0, pinned: 0, waiting: 0, done: 0, snoozed: 0 } as never, rows });
  return inboxItems(vm.sections, { row: ROW, header: HEADER });
}

const inboxSnippet = createRawSnippet((item: () => InboxItem) => ({
  render: () => {
    const it = item();
    return it.kind === "header" ? `<span class="h">${it.title}</span>` : `<span class="t">${it.bucket}/${it.view.row.node_id}</span>`;
  },
}));

function mountInbox(items: InboxItem[], extra: Record<string, unknown> = {}) {
  const r = render(VirtualList<InboxItem>, { items, viewportHeight: VH, overscan: OVERSCAN, label: "Inbox", row: inboxSnippet, ...extra });
  return { ...r, list: screen.getByRole("listbox", { name: "Inbox" }) };
}

const selectedKeys = () => options().filter((o) => o.getAttribute("aria-selected") === "true").map((o) => o.dataset.key);

// --- U4 clause 3 (#72): a PR in two sections renders as two rows; DOM stays bounded ---
describe("U4 clause 3 (#72): a pinned PR in two buckets renders as two rows, DOM still bounded", () => {
  it("clause 3: reviewer repro: NeedsMe [P02, P07] + Pinned [P02] renders without throwing, distinct keys and ids", () => {
    const items = inbox({ NeedsMe: [inboxRow({ node_id: "P02" }), inboxRow({ node_id: "P07" })], Pinned: [inboxRow({ node_id: "P02", pinned: true })] });
    expect(() => mountInbox(items)).not.toThrow();
    expect(options().map((o) => o.textContent)).toEqual(["NeedsMe/P02", "NeedsMe/P07", "Pinned/P02"]);
    expect(keys()).toEqual([rowKey("NeedsMe", "P02"), rowKey("NeedsMe", "P07"), rowKey("Pinned", "P02")]);
    expect(options().map((o) => o.dataset.id)).toEqual(["P02", "P07", "P02"]);
    const ids = options().map((o) => o.id);
    expect(new Set(ids).size).toBe(3);
    expect(new Set(keys()).size).toBe(3);
    // every shown row is counted, the duplicate included; headers are not
    expect(options().map((o) => o.getAttribute("aria-setsize"))).toEqual(["3", "3", "3"]);
    expect(options().map((o) => o.getAttribute("aria-posinset"))).toEqual(["1", "2", "3"]);
  });

  it("clause 3: 1000 shown rows with 100 pinned PRs duplicated render the same bounded DOM count as 200", async () => {
    const bound = maxRendered(VH, HEADER, OVERSCAN);
    const counts: Record<number, number[]> = {};
    for (const [n, dup] of [[200, 20], [1000, 100]] as const) {
      const needs = Array.from({ length: n - dup }, (_, i) => inboxRow({ node_id: `P${i}` }));
      const items = inbox({ NeedsMe: needs, Pinned: needs.slice(0, dup).map((r) => inboxRow({ ...r, pinned: true })) });
      const { list, unmount } = mountInbox(items);
      counts[n] = [options().length];
      expect(options()[0].getAttribute("aria-setsize")).toBe(String(n));
      const pinnedTop = HEADER + (n - dup) * ROW; // top of the Pinned header
      for (const y of [HEADER + ROW * 100, pinnedTop - ROW * 3, 1e9]) {
        await scrollTo(list, y);
        counts[n].push(options().length);
        expect(options().length).toBeLessThanOrEqual(bound);
        expect(new Set(options().map((o) => o.id)).size).toBe(options().length);
      }
      // at the section boundary both copies of P0 are distinct options
      await scrollTo(list, pinnedTop - ROW * 3);
      expect(keys()).toContain(rowKey("Pinned", "P0"));
      unmount();
    }
    expect(counts[1000]).toEqual(counts[200]);
  });

  it("clause 3: duplicate item keys from a caller do not crash; later copies are renamed deterministically", () => {
    const items: Item[] = [
      { key: "A", height: ROW, title: "A1" },
      { key: "A", height: ROW, title: "A2" },
      { key: "B", height: ROW, title: "B" },
      { key: "A", height: ROW, title: "A3" },
    ];
    expect(() => mount(items)).not.toThrow();
    expect(options().map((o) => o.textContent)).toEqual(["A1", "A2", "B", "A3"]);
    expect(keys()).toEqual(["A", "A\u00002", "B", "A\u00003"]);
    expect(new Set(options().map((o) => o.id)).size).toBe(4);
  });

  it("clause 3: hostile node_ids in two sections still give unique, DOM-safe option ids", () => {
    const hostile = ["", ":", "Pinned:x", "row:Pinned:", "a b", '"><img src=x>', "\u0000", "PR_kwDO=", "😀", "NeedsMe"];
    const items = inbox({ NeedsMe: hostile.map((h) => inboxRow({ node_id: h })), Pinned: hostile.map((h) => inboxRow({ node_id: h, pinned: true })) });
    mountInbox(items, { viewportHeight: 5000 });
    expect(options()).toHaveLength(20);
    const ids = options().map((o) => o.id);
    expect(new Set(ids).size).toBe(20);
    for (const id of ids) expect(id).toMatch(/^vl-[0-9a-f]*$/);
    // each id resolves back to its own option (aria-activedescendant works for every copy)
    for (const o of options()) expect(document.getElementById(o.id)).toBe(o);
  });
});

// --- U4 clause 3 (#72): selection follows the PR (both copies); focus follows the row ---
describe("U4 clause 3 (#72): a PR shown twice: selection on both copies, focus on one row", () => {
  const P = (id: string) => inboxRow({ node_id: id });
  const base = () => ({ NeedsMe: [P("P02"), P("P07")], Pinned: [inboxRow({ node_id: "P02", pinned: true })] });

  it("clause 3: selecting a PR highlights both rows showing it; only the focused copy is focused", async () => {
    let chosen: [string, string] | null = null;
    const { list } = mountInbox(inbox(base()), { onselect: (id: string, key: string) => (chosen = [id, key]) });
    await fireEvent.click(screen.getByText("Pinned/P02"));
    expect(chosen).toEqual(["P02", rowKey("Pinned", "P02")]);
    expect(focusedOption(list)?.dataset.key).toBe(rowKey("Pinned", "P02"));
    expect(list.querySelectorAll(".focused")).toHaveLength(1);
  });

  it("clause 3: selectedId highlights every copy (aria-selected on each)", () => {
    mountInbox(inbox(base()), { selectedId: "P02" });
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "P02"), rowKey("Pinned", "P02")]);
  });

  it("clause 3: focus on the second copy stays on the second copy when rows are added above; selection stays on both", async () => {
    const pinned = rowKey("Pinned", "P02");
    const { list, rerender } = mountInbox(inbox(base()), { focusedKey: pinned, selectedId: "P02" });
    expect(focusedOption(list)?.dataset.key).toBe(pinned);
    const more = Array.from({ length: 30 }, (_, i) => P(`N${i}`));
    await rerender({ items: inbox({ NeedsMe: [...more, P("P02"), P("P07")], Pinned: [inboxRow({ node_id: "P02", pinned: true })] }) });
    flushSync();
    const f = focusedOption(list)!;
    expect(f.dataset.key).toBe(pinned);
    expect(f.textContent).toBe("Pinned/P02");
    expect(inView(list, f)).toBe(true);
    expect(selectedKeys()).toContain(pinned);
    // the NeedsMe copy is selected too wherever it renders
    for (const o of options()) expect(o.getAttribute("aria-selected")).toBe(String(o.dataset.id === "P02"));
    // and rows removed above keep focus on the second copy
    await rerender({ items: inbox({ NeedsMe: [P("P07")], Pinned: [inboxRow({ node_id: "P02", pinned: true })] }) });
    flushSync();
    expect(focusedOption(list)?.dataset.key).toBe(pinned);
    expect(selectedKeys()).toEqual([pinned]);
  });

  it("clause 3: moveFocusBy walks through both copies, each in view, and Enter selects the PR from the focused copy", async () => {
    let chosen: [string, string] | null = null;
    const { list, component } = mountInbox(inbox(base()), { onselect: (id: string, key: string) => (chosen = [id, key]) });
    const seen: (string | undefined)[] = [];
    for (let i = 0; i < 3; i++) {
      component.moveFocusBy(1);
      flushSync();
      seen.push(focusedOption(list)?.dataset.key);
      expect(inView(list, focusedOption(list))).toBe(true);
    }
    expect(seen).toEqual([rowKey("NeedsMe", "P02"), rowKey("NeedsMe", "P07"), rowKey("Pinned", "P02")]);
    await fireEvent.keyDown(list, { key: "Enter" });
    expect(chosen).toEqual(["P02", rowKey("Pinned", "P02")]);
    component.moveFocusBy(-2);
    flushSync();
    expect(focusedOption(list)?.dataset.key).toBe(rowKey("NeedsMe", "P02"));
  });
});

// --- U4 clause 2 (#72): Enter fires exactly once with the central keymap attached ---
describe("U4 clause 2 (#72): Enter on the list with the real keymap on window fires exactly once", () => {
  function setup(keymapEnter: boolean) {
    const km = createKeymap({ platform: "other" });
    const detach = km.attach(window);
    const log: string[] = [];
    const m = mount(rows(50), { focusedKey: "PR_3", keymapEnter, onselect: (id: string) => log.push(`select:${id}`) });
    km.register("list.open", () => {
      log.push("list.open");
      m.component.selectFocused();
    });
    return { ...m, log, done: () => (detach(), km.dispose()) };
  }

  it("clause 2: without keymapEnter the list selects and stops the event: list.open does not also run", async () => {
    const { list, log, done } = setup(false);
    await fireEvent.keyDown(list, { key: "Enter" });
    expect(log).toEqual(["select:PR_3"]);
    await fireEvent.keyDown(list, { key: "Enter" });
    expect(log).toEqual(["select:PR_3", "select:PR_3"]);
    done();
  });

  it("clause 2: with keymapEnter the keymap owns Enter: list.open runs once and selects once", async () => {
    const { list, log, done } = setup(true);
    await fireEvent.keyDown(list, { key: "Enter" });
    expect(log).toEqual(["list.open", "select:PR_3"]);
    await fireEvent.keyDown(list, { key: " " });
    expect(log).toEqual(["list.open", "select:PR_3", "select:PR_3"]);
    done();
  });
});
