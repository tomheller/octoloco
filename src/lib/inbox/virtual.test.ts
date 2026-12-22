// U4 (#72): the pure windowing math, fuzzed against naive references.
import { describe, expect, it } from "vitest";
import { inboxRow } from "./fixtures";
import { inboxViewModel } from "./viewModel";
import {
  buildModel,
  clampScroll,
  focusInView,
  inboxItems,
  indexAt,
  listWindow,
  maxRendered,
  moveFocus,
  moveFocusKey,
  onScroll,
  optionId,
  prefixOffsets,
  reveal,
  rowKey,
  sync,
  uniqueKeys,
  visibleRange,
  type VirtualItem,
} from "./virtual";

// Small deterministic PRNG (mulberry32) so failures reproduce.
function rng(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const int = (r: () => number, lo: number, hi: number) => lo + Math.floor(r() * (hi - lo + 1));

/** Naive reference: scan every item, keep the ones intersecting the viewport, widen by overscan. */
function naiveRange(heights: number[], vh: number, scrollTop: number, overscan: number) {
  const total = heights.reduce((a, b) => a + b, 0);
  if (heights.length === 0 || vh <= 0) return { start: 0, end: 0 };
  const top = Math.min(Math.max(0, scrollTop), Math.max(0, total - vh));
  const bottom = top + vh;
  let y = 0;
  const hit: number[] = [];
  heights.forEach((h, i) => {
    if (y + h > top && y < bottom) hit.push(i);
    y += h;
  });
  return {
    start: Math.max(0, hit[0] - overscan),
    end: Math.min(heights.length, hit[hit.length - 1] + 1 + overscan),
  };
}

function randomHeights(r: () => number, n: number): number[] {
  const mode = int(r, 0, 2);
  return Array.from({ length: n }, () => (mode === 0 ? 40 : mode === 1 ? int(r, 1, 120) : int(r, 1, 4) * 16));
}

function items(n: number, height = 40, prefix = "PR_"): VirtualItem[] {
  return Array.from({ length: n }, (_, i) => ({ key: `${prefix}${i}`, height }));
}

// --- U4 clause 1 (#72): bounded window math (only rows in and near the viewport) ---
describe("U4 clause 1 (#72): window math renders only rows in and near the viewport", () => {
  it("clause 1: visibleRange matches a naive scan over 3000 random sizes (0 rows, 1 row, last row, beyond end, negative)", () => {
    const r = rng(64);
    for (let t = 0; t < 3000; t++) {
      const n = [0, 1, 2, int(r, 3, 50), int(r, 50, 1200)][int(r, 0, 4)];
      const heights = randomHeights(r, n);
      const total = heights.reduce((a, b) => a + b, 0);
      const vh = [0, int(r, 1, 30), int(r, 100, 900), total + 50][int(r, 0, 3)];
      const st = [-int(r, 1, 500), 0, int(r, 0, total), total, total + int(r, 1, 999), Infinity, NaN][int(r, 0, 6)];
      const os = int(r, 0, 6);
      const want = naiveRange(heights, vh, Number.isFinite(st) ? st : st === Infinity ? 1e15 : 0, os);
      expect(visibleRange(prefixOffsets(heights), vh, st, os), JSON.stringify({ heights: n, vh, st, os })).toEqual(want);
    }
  });

  it("clause 1: edge cases: 0 rows, 1 row, last row, scrollTop beyond end and negative", () => {
    expect(visibleRange(prefixOffsets([]), 400, 0, 3)).toEqual({ start: 0, end: 0 });
    expect(visibleRange(prefixOffsets([40]), 400, 999, 3)).toEqual({ start: 0, end: 1 });
    const off = prefixOffsets(new Array(100).fill(40)); // total 4000
    expect(visibleRange(off, 400, 1e9, 0)).toEqual({ start: 90, end: 100 }); // clamped to the end: last row shown
    expect(visibleRange(off, 400, -50, 0)).toEqual({ start: 0, end: 10 });
    expect(visibleRange(off, 400, 3600, 2)).toEqual({ start: 88, end: 100 });
    expect(visibleRange(off, 400, 20, 0)).toEqual({ start: 0, end: 11 }); // half rows at both edges
  });

  it("clause 1: rendered count never exceeds maxRendered, which does not depend on the row count", () => {
    const r = rng(7);
    for (const n of [200, 1000, 10000]) {
      const model = buildModel(items(n, 52), 520, 4);
      const bound = maxRendered(520, 52, 4);
      expect(bound).toBe(19);
      for (let t = 0; t < 300; t++) {
        const w = listWindow(model, int(r, -100, n * 52 + 100));
        expect(w.rows.length).toBeLessThanOrEqual(bound);
        expect(w.totalHeight).toBe(n * 52);
      }
    }
  });

  it("clause 1: offsets, total height and row tops agree with a running sum", () => {
    const r = rng(11);
    for (let t = 0; t < 200; t++) {
      const heights = randomHeights(r, int(r, 0, 300));
      const model = buildModel(heights.map((height, i) => ({ key: `k${i}`, height })), 300, 2);
      const w = listWindow(model, int(r, 0, 20000));
      for (const row of w.rows) {
        expect(row.top).toBe(heights.slice(0, row.index).reduce((a, b) => a + b, 0));
        expect(row.height).toBe(heights[row.index]);
        expect(row.key).toBe(`k${row.index}`);
      }
      expect(w.totalHeight).toBe(heights.reduce((a, b) => a + b, 0));
    }
  });

  it("clause 1: indexAt and clampScroll basics", () => {
    const off = prefixOffsets([10, 20, 30]);
    expect([indexAt(off, -5), indexAt(off, 0), indexAt(off, 9.9), indexAt(off, 10), indexAt(off, 59), indexAt(off, 99)]).toEqual([0, 0, 0, 1, 2, 2]);
    expect(indexAt(prefixOffsets([]), 0)).toBe(-1);
    expect([clampScroll(-1, 100, 40), clampScroll(70, 100, 40), clampScroll(NaN, 100, 40), clampScroll(5, 10, 40)]).toEqual([0, 60, 0, 0]);
    expect(prefixOffsets([0, -3, NaN])).toEqual([0, 1, 2, 3]); // bad heights count as 1px
  });
});

// --- U4 clause 2 (#72): focus stays in view; selection keyed by node_id ---
describe("U4 clause 2 (#72): focus stays in view while scrolling and moving focus", () => {
  const fullyVisible = (off: number[], i: number, st: number, vh: number) => off[i] >= st && off[i + 1] <= st + vh;

  it("clause 2: reveal makes the focused row fully visible with the smallest scroll (fuzzed)", () => {
    const r = rng(2);
    for (let t = 0; t < 3000; t++) {
      const n = int(r, 1, 400);
      const heights = randomHeights(r, n);
      const off = prefixOffsets(heights);
      const vh = int(r, 50, 800);
      const total = off[n];
      const st = clampScroll(int(r, -200, total + 200), total, vh);
      const i = [0, n - 1, int(r, 0, n - 1)][int(r, 0, 2)];
      const got = reveal(off, i, vh, st);
      expect(got).toBe(clampScroll(got, total, vh));
      if (heights[i] <= vh) expect(fullyVisible(off, i, got, vh)).toBe(true);
      else expect(got).toBe(clampScroll(off[i], total, vh));
      if (fullyVisible(off, i, st, vh)) expect(got).toBe(st);
      else if (heights[i] <= vh) expect(got === clampScroll(off[i], total, vh) || got === clampScroll(off[i + 1] - vh, total, vh)).toBe(true);
    }
  });

  it("clause 2: moveFocus steps over headers and clamps at the ends (vs a naive walk)", () => {
    const r = rng(3);
    for (let t = 0; t < 2000; t++) {
      const n = int(r, 0, 30);
      const f = Array.from({ length: n }, () => r() < 0.75);
      const idx = int(r, -1, n);
      const d = int(r, -5, 5);
      const ids = f.flatMap((x, i) => (x ? [i] : []));
      let want: number;
      if (ids.length === 0) want = -1;
      else if (idx < 0 || idx >= n) want = d < 0 ? ids[ids.length - 1] : ids[0];
      else if (f[idx]) want = ids[Math.min(ids.length - 1, Math.max(0, ids.indexOf(idx) + d))];
      else {
        // between focusable rows: the slot sits between ids[k-1] and ids[k]
        const k = ids.filter((i) => i < idx).length;
        if (d === 0) want = ids[Math.min(k, ids.length - 1)];
        else if (d > 0) want = ids[Math.min(ids.length - 1, k + d - 1)];
        else want = ids[Math.max(0, k + d)];
      }
      expect(moveFocus(f, idx, d), JSON.stringify({ f, idx, d })).toBe(want);
    }
  });

  it("clause 2: scrolling past the focused row moves focus to the nearest fully visible row (fuzzed)", () => {
    const r = rng(4);
    for (let t = 0; t < 2000; t++) {
      const n = int(r, 1, 300);
      const its = randomHeights(r, n).map((height, i) => ({ key: `k${i}`, height: Math.max(height, 8), focusable: r() < 0.85 }));
      const model = buildModel(its, int(r, 200, 600), 2);
      const idx = int(r, 0, n - 1);
      const st = int(r, -50, model.offsets[n] + 50);
      const got = focusInView(model, idx, st);
      const cst = clampScroll(st, model.offsets[n], model.viewportHeight);
      const anyFull = its.some((it, i) => it.focusable && fullyVisible(model.offsets, i, cst, model.viewportHeight));
      if (fullyVisible(model.offsets, idx, cst, model.viewportHeight)) expect(got).toBe(idx);
      else if (anyFull) {
        expect(model.focusable[got]).toBe(true);
        expect(fullyVisible(model.offsets, got, cst, model.viewportHeight)).toBe(true);
      }
    }
  });

  it("clause 2: onScroll keeps focus in view; moveFocusKey + sync reveal it", () => {
    const model = buildModel(items(1000, 40), 400, 3);
    expect(onScroll(model, "PR_0", 4000)).toEqual({ scrollTop: 4000, focusedKey: "PR_100" });
    expect(onScroll(model, "PR_500", 4000)).toEqual({ scrollTop: 4000, focusedKey: "PR_109" });
    expect(onScroll(model, "PR_105", 4000)).toEqual({ scrollTop: 4000, focusedKey: "PR_105" });
    expect(onScroll(model, null, -10)).toEqual({ scrollTop: 0, focusedKey: null });
    const key = moveFocusKey(model, "PR_109", 1);
    expect(key).toBe("PR_110");
    const s = sync({ model, focusedKey: "PR_109" }, { model, focusedKey: key, scrollTop: 4000 });
    expect(s).toEqual({ scrollTop: 4040, focusedKey: "PR_110" });
    expect(sync(null, { model, focusedKey: "PR_999", scrollTop: 0 }).scrollTop).toBe(39600);
  });
});

describe("U4 clause 2 (#72): selection and focus stay on the same PR when rows change above it", () => {
  it("clause 2: rows added above the focused row shift scrollTop so it keeps its screen position", () => {
    const before = buildModel(items(200, 40), 400, 2);
    const added = buildModel([...items(5, 40, "NEW_"), ...items(200, 40)], 400, 2);
    const s = sync({ model: before, focusedKey: "PR_50" }, { model: added, focusedKey: "PR_50", scrollTop: 1900 });
    expect(s).toEqual({ scrollTop: 2100, focusedKey: "PR_50" });
    // the row's top relative to the viewport is unchanged: 50*40-1900 === 55*40-2100
    expect(added.offsets[55] - s.scrollTop).toBe(before.offsets[50] - 1900);
  });

  it("clause 2: rows removed above keep focus on the same key; a removed focused row falls back to its old slot", () => {
    const before = buildModel(items(200, 40), 400, 2);
    const removed = buildModel(items(200, 40).filter((_, i) => i < 10 || i >= 20), 400, 2);
    expect(sync({ model: before, focusedKey: "PR_50" }, { model: removed, focusedKey: "PR_50", scrollTop: 1900 })).toEqual({ scrollTop: 1500, focusedKey: "PR_50" });
    const gone = buildModel(items(200, 40).filter((_, i) => i !== 50), 400, 2);
    expect(sync({ model: before, focusedKey: "PR_50" }, { model: gone, focusedKey: "PR_50", scrollTop: 1900 }).focusedKey).toBe("PR_51");
  });

  it("clause 2: fuzz: after random inserts/removals above, the focused key's on-screen offset is preserved when room allows", () => {
    const r = rng(5);
    for (let t = 0; t < 1000; t++) {
      const n = int(r, 20, 400);
      const base = items(n, 40);
      const fi = int(r, 10, n - 1);
      const before = buildModel(base, 400, 2);
      const st = reveal(before.offsets, fi, 400, int(r, 0, n * 40));
      const ins = int(r, 0, 20);
      const del = int(r, 0, Math.min(9, fi));
      const next = [...items(ins, 40, "NEW_"), ...base.slice(del)];
      const after = buildModel(next, 400, 2);
      const s = sync({ model: before, focusedKey: `PR_${fi}` }, { model: after, focusedKey: `PR_${fi}`, scrollTop: st });
      expect(s.focusedKey).toBe(`PR_${fi}`);
      const ni = after.keys.indexOf(`PR_${fi}`);
      expect(after.offsets[ni] - s.scrollTop).toBe(before.offsets[fi] - st);
    }
  });
});

describe("U4 (#72): ids and inbox sections", () => {
  it("optionId is DOM-safe and injective", () => {
    const keys = ["PR_kwDO=", "PR_kwDO+", "a b", "", "PR_kwDO_"];
    const ids = keys.map((k) => optionId("vl", k));
    expect(new Set(ids).size).toBe(keys.length);
    for (const id of ids) expect(id).toMatch(/^vl-[0-9a-f]*$/);
  });

  it("inboxItems: header per section (not focusable), rows keyed by node_id, collapsed sections show only their header", () => {
    const vm = inboxViewModel({
      tally: { needs_me: 2, pinned: 0, waiting: 1, done: 0, snoozed: 0 } as never,
      rows: {
        NeedsMe: [inboxRow({ node_id: "A", title: "A", bucket: "NEEDS_ME" }), inboxRow({ node_id: "B", title: "B", bucket: "NEEDS_ME" })],
        Waiting: [inboxRow({ node_id: "C", title: "C", bucket: "WAITING" })],
      },
    });
    const its = inboxItems(vm.sections, { row: 52, header: 32 });
    expect(its.map((i) => i.key)).toEqual(["section:NeedsMe", rowKey("NeedsMe", "A"), rowKey("NeedsMe", "B"), "section:Pinned", "section:Waiting", "section:Done", "section:Snoozed"]);
    expect(its.map((i) => i.height)).toEqual([32, 52, 52, 32, 32, 32, 32]);
    const m = buildModel(its, 300);
    expect(m.setsize).toBe(2);
    expect(m.posinset).toEqual([0, 1, 2, 0, 0, 0, 0]);
    expect(moveFocusKey(m, null, 1)).toBe(rowKey("NeedsMe", "A"));
    expect(moveFocusKey(m, rowKey("NeedsMe", "B"), 1)).toBe(rowKey("NeedsMe", "B"));
  });
});

// --- U4 clause 3 (#72): row keys are unique per section; a PR in two buckets is two rows ---
describe("U4 clause 3 (#72): row keys per section, PR id for selection", () => {
  it("clause 3: reviewer repro: P02 in NeedsMe and Pinned gives two distinct keys, one id, both counted in setsize", () => {
    const vm = inboxViewModel({ tally: { needs_me: 2, pinned: 1, waiting: 0, done: 0, snoozed: 0 } as never, rows: { NeedsMe: [inboxRow({ node_id: "P02", title: "P02" }), inboxRow({ node_id: "P07", title: "P07" })], Pinned: [inboxRow({ node_id: "P02", title: "P02", pinned: true })] } });
    const its = inboxItems(vm.sections, { row: 52, header: 32 });
    const rowsOnly = its.filter((i) => i.kind === "row");
    expect(rowsOnly.map((i) => i.key)).toEqual(["row:NeedsMe:P02", "row:NeedsMe:P07", "row:Pinned:P02"]);
    expect(rowsOnly.map((i) => i.id)).toEqual(["P02", "P07", "P02"]);
    const m = buildModel(its, 300);
    expect(new Set(m.keys).size).toBe(m.keys.length);
    expect(m.setsize).toBe(3);
    expect(m.ids.filter((x) => x === "P02")).toHaveLength(2);
    // focus walks through both copies
    const walk: (string | null)[] = [];
    let k: string | null = null;
    for (let i = 0; i < 3; i++) walk.push((k = moveFocusKey(m, k, 1)));
    expect(walk).toEqual(["row:NeedsMe:P02", "row:NeedsMe:P07", "row:Pinned:P02"]);
  });

  it("clause 3: rowKey is injective over (bucket, hostile node_id) and never collides with a header key", () => {
    const ids = ["", ":", "a:b", "Pinned:x", "NeedsMe", "section:Pinned", "\u0000", "😀", "a b"];
    const buckets = ["NeedsMe", "Pinned", "Waiting", "Done"] as const;
    const all = buckets.flatMap((b) => ids.map((id) => rowKey(b, id)));
    expect(new Set(all).size).toBe(all.length);
    for (const b of buckets) expect(all).not.toContain(`section:${b}`);
    const opt = all.map((k) => optionId("vl", k));
    expect(new Set(opt).size).toBe(opt.length);
  });

  it("clause 3: uniqueKeys keeps first copies and renames later ones deterministically, avoiding given keys", () => {
    expect(uniqueKeys(["a", "b", "c"])).toEqual(["a", "b", "c"]);
    expect(uniqueKeys(["a", "a", "a"])).toEqual(["a", "a\u00002", "a\u00003"]);
    expect(uniqueKeys(["a", "a", "a\u00002"])).toEqual(["a", "a\u00003", "a\u00002"]);
    const r = rng(71);
    for (let t = 0; t < 500; t++) {
      const ks = Array.from({ length: int(r, 0, 30) }, () => ["x", "y", "x\u00002", ""][int(r, 0, 3)]);
      const u = uniqueKeys(ks);
      expect(new Set(u).size).toBe(ks.length);
      expect(uniqueKeys(ks)).toEqual(u);
      ks.forEach((k, i) => (ks.indexOf(k) === i ? expect(u[i]).toBe(k) : undefined));
    }
  });
});
