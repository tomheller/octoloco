// Virtualized list math (U4; #72).
//
// Pure: no Svelte, no DOM, no clock. VirtualList.svelte only renders what
// these functions return; every number it puts on screen comes from here.
//
// Design
//   - The list is one flat array of items, each with a stable `key` and a
//     pixel `height`. Section headers (Needs me, Pinned, Waiting, Done) are
//     items of their own (`section:<Bucket>`, `focusable: false`), so headers
//     are windowed like rows and the DOM stays bounded however long a section
//     is. `inboxItems` builds that array from the view model's sections; a
//     collapsed section contributes its header only.
//   - Row key vs PR id. The backend puts a pinned PR in two buckets at once
//     (Pinned and its own Needs me / Waiting / Done bucket), and Needs me and
//     Pinned are both expanded by default, so one PR can be shown as two rows.
//     So a row's `key` is per ROW: `rowKey(bucket, node_id)` =
//     `row:<bucket>:<node_id>`, unique per section (the bucket is
//     URI-encoded, so it holds no ':' and the first ':' after it ends it; the
//     node_id is the raw tail, whatever characters it holds). A row's `id` is
//     the PR: its node_id. Keys drive everything per row: DOM keys of the
//     keyed each, option ids, focus, posinset and scroll anchoring. Ids drive
//     selection only.
//   - Decision for a PR shown twice:
//       * Selection is per PR: selecting it highlights EVERY row showing it
//         (aria-selected on each copy). It stays on the same PR (by id) when
//         rows are added or removed above.
//       * Focus is per row: only the focused copy is focused, and focus stays
//         on that same row (section + node_id) when rows change above it.
//       * aria-setsize / aria-posinset count every shown focusable row,
//         duplicates included (the listbox shows that many options); headers
//         are never counted.
//   - Keys are unique by construction from `inboxItems`. If a caller still
//     passes duplicate keys, `buildModel` keeps the first one as given and
//     renames each later copy deterministically (`uniqueKeys`), so the list
//     never crashes on a duplicate keyed each; the renamed copy keeps its id.
//   - Layout is a prefix sum of heights (`offsets[i]` = top of item i,
//     `offsets[n]` = total height). The visible window is found by binary
//     search, then widened by `overscan` items on each side. So the number
//     of rendered items is at most `maxRendered(viewport, minHeight,
//     overscan)`, a constant that does not depend on how many items exist.
//   - Focus and selection are keys / ids, never indices. When items are added
//     or removed above the focused row, `sync` shifts scrollTop by how far
//     that row moved, so it keeps its place on screen.
//   - Focus stays in view: moving focus (`moveFocus`, later j/k) scrolls the
//     focused row fully into view (`reveal`); scrolling the viewport past the
//     focused row moves focus to the nearest fully visible row
//     (`focusInView`).
//
// jsdom has no layout, so the viewport height and item heights are inputs,
// not measurements.

import type { Bucket } from "../bindings";
import type { InboxRowView, InboxSection } from "./viewModel";

export interface VirtualItem {
  /** Stable, unique per row: `rowKey(bucket, node_id)`, or `section:<Bucket>` for a header. */
  key: string;
  /** What selection tracks (a PR's node_id); several rows may share it. Defaults to `key`. */
  id?: string;
  /** Pixel height, > 0. Non-finite or non-positive heights count as 1. */
  height: number;
  /** False for section headers: focus and aria-setsize skip them. Default true. */
  focusable?: boolean;
}

export interface Model {
  /** Unique per item (see uniqueKeys). */
  keys: string[];
  /** Selection identity per item (`item.id ?? item.key`); may repeat. */
  ids: string[];
  /** offsets[i] = top of item i; offsets[n] = total height. Length n + 1. */
  offsets: number[];
  focusable: boolean[];
  /** posinset (1-based) among focusable items, 0 for non-focusable ones. */
  posinset: number[];
  setsize: number;
  viewportHeight: number;
  overscan: number;
}

export interface Range {
  /** First rendered index (inclusive). */
  start: number;
  /** One past the last rendered index (exclusive). start === end when empty. */
  end: number;
}

export interface WindowRow {
  index: number;
  key: string;
  top: number;
  height: number;
}

export interface ListWindow extends Range {
  totalHeight: number;
  scrollTop: number;
  rows: WindowRow[];
}

function safeHeight(h: number): number {
  return Number.isFinite(h) && h > 0 ? h : 1;
}

function safeCount(n: number): number {
  return Number.isFinite(n) && n > 0 ? Math.floor(n) : 0;
}

function safeLength(n: number): number {
  return Number.isFinite(n) && n > 0 ? n : 0;
}

/** Prefix sums of item heights; length heights.length + 1. */
export function prefixOffsets(heights: readonly number[]): number[] {
  const out = new Array<number>(heights.length + 1);
  out[0] = 0;
  for (let i = 0; i < heights.length; i++) out[i + 1] = out[i] + safeHeight(heights[i]);
  return out;
}

/**
 * Keys made unique, deterministically: the first occurrence of a key is kept
 * as given; each later copy becomes `<key>\u0000<n>` with the smallest n >= 2
 * that collides with no given key and no key already produced.
 */
export function uniqueKeys(keys: readonly string[]): string[] {
  const given = new Set(keys);
  const used = new Set<string>();
  return keys.map((k) => {
    if (!used.has(k)) {
      used.add(k);
      return k;
    }
    let n = 2;
    while (given.has(`${k}\u0000${n}`) || used.has(`${k}\u0000${n}`)) n++;
    const out = `${k}\u0000${n}`;
    used.add(out);
    return out;
  });
}

export function buildModel(
  items: readonly VirtualItem[],
  viewportHeight: number,
  overscan = 0,
): Model {
  const focusable = items.map((it) => it.focusable !== false);
  const posinset: number[] = [];
  let setsize = 0;
  for (const f of focusable) posinset.push(f ? ++setsize : 0);
  return {
    keys: uniqueKeys(items.map((it) => it.key)),
    ids: items.map((it) => it.id ?? it.key),
    offsets: prefixOffsets(items.map((it) => it.height)),
    focusable,
    posinset,
    setsize,
    viewportHeight: safeLength(viewportHeight),
    overscan: safeCount(overscan),
  };
}

export function totalHeight(offsets: readonly number[]): number {
  return offsets[offsets.length - 1] ?? 0;
}

/** scrollTop clamped to [0, max(0, total - viewport)]; NaN counts as 0. */
export function clampScroll(scrollTop: number, total: number, viewportHeight: number): number {
  const max = Math.max(0, total - safeLength(viewportHeight));
  if (!Number.isFinite(scrollTop) || scrollTop < 0) return scrollTop === Infinity ? max : 0;
  return Math.min(scrollTop, max);
}

/** Index of the item covering pixel y (clamped to [0, n-1]); -1 when empty. */
export function indexAt(offsets: readonly number[], y: number): number {
  const n = offsets.length - 1;
  if (n <= 0) return -1;
  let lo = 0;
  let hi = n - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (offsets[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/** Items intersecting [scrollTop, scrollTop + viewport), widened by overscan on each side. */
export function visibleRange(
  offsets: readonly number[],
  viewportHeight: number,
  scrollTop: number,
  overscan = 0,
): Range {
  const n = offsets.length - 1;
  const vh = safeLength(viewportHeight);
  if (n <= 0 || vh === 0) return { start: 0, end: 0 };
  const top = clampScroll(scrollTop, totalHeight(offsets), vh);
  const bottom = top + vh;
  const first = indexAt(offsets, top);
  let last = indexAt(offsets, bottom);
  if (offsets[last] >= bottom && last > first) last--; // item starting exactly at the bottom edge is not visible
  const o = safeCount(overscan);
  return { start: Math.max(0, first - o), end: Math.min(n, last + 1 + o) };
}

/** Upper bound on rendered items: independent of the item count. */
export function maxRendered(viewportHeight: number, minItemHeight: number, overscan = 0): number {
  return Math.ceil(safeLength(viewportHeight) / safeHeight(minItemHeight)) + 1 + 2 * safeCount(overscan);
}

export function listWindow(model: Model, scrollTop: number): ListWindow {
  const total = totalHeight(model.offsets);
  const st = clampScroll(scrollTop, total, model.viewportHeight);
  const { start, end } = visibleRange(model.offsets, model.viewportHeight, st, model.overscan);
  const rows: WindowRow[] = [];
  for (let i = start; i < end; i++) {
    rows.push({ index: i, key: model.keys[i], top: model.offsets[i], height: model.offsets[i + 1] - model.offsets[i] });
  }
  return { start, end, totalHeight: total, scrollTop: st, rows };
}

/**
 * Smallest scroll change that shows item `index` fully: unchanged if it
 * already is; aligned to the top if it is above (or taller than the
 * viewport); aligned to the bottom if it is below. Result is clamped.
 */
export function reveal(
  offsets: readonly number[],
  index: number,
  viewportHeight: number,
  scrollTop: number,
): number {
  const total = totalHeight(offsets);
  const vh = safeLength(viewportHeight);
  const st = clampScroll(scrollTop, total, vh);
  const n = offsets.length - 1;
  if (index < 0 || index >= n || !Number.isInteger(index)) return st;
  const top = offsets[index];
  const bottom = offsets[index + 1];
  if (top < st || bottom - top > vh) return clampScroll(top, total, vh);
  if (bottom > st + vh) return clampScroll(bottom - vh, total, vh);
  return st;
}

/** Next focusable index from `index` moving by `delta` steps, clamped at the ends; -1 if none. */
export function moveFocus(
  focusable: readonly boolean[],
  index: number,
  delta: number,
): number {
  const n = focusable.length;
  const firstF = focusable.indexOf(true);
  if (firstF < 0) return -1;
  const lastF = focusable.lastIndexOf(true);
  if (index < 0 || index >= n || !Number.isInteger(index)) return delta < 0 ? lastF : firstF;
  const step = Math.sign(delta);
  let steps = Math.abs(Math.trunc(delta));
  let i = index;
  if (!focusable[i]) {
    // From a non-focusable spot, the first step lands on the nearest focusable in that direction.
    const near = nearestFocusable(focusable, i, step || 1);
    if (step === 0) return near;
    i = near;
    if ((step > 0 && near > index) || (step < 0 && near < index)) steps--;
  }
  while (steps > 0) {
    let j = i + step;
    while (j >= 0 && j < n && !focusable[j]) j += step;
    if (j < 0 || j >= n) break;
    i = j;
    steps--;
  }
  return i;
}

function nearestFocusable(focusable: readonly boolean[], from: number, dir: number): number {
  for (let j = from; j >= 0 && j < focusable.length; j += dir) if (focusable[j]) return j;
  for (let j = from; j >= 0 && j < focusable.length; j -= dir) if (focusable[j]) return j;
  return -1;
}

/**
 * The focused index after the viewport scrolled to `scrollTop`: unchanged if
 * that row is fully visible (or nothing is focused); otherwise the nearest
 * fully visible focusable row; if none is fully visible, the nearest
 * focusable row that is partly visible; otherwise unchanged.
 */
export function focusInView(model: Model, index: number, scrollTop: number): number {
  const { offsets, focusable } = model;
  const n = offsets.length - 1;
  if (index < 0 || index >= n) return index;
  const vh = model.viewportHeight;
  const st = clampScroll(scrollTop, totalHeight(offsets), vh);
  const bottom = st + vh;
  const full = (i: number) => offsets[i] >= st && offsets[i + 1] <= bottom;
  const part = (i: number) => offsets[i + 1] > st && offsets[i] < bottom;
  if (full(index)) return index;
  const above = offsets[index] < st;
  const order: number[] = [];
  const { start, end } = visibleRange(offsets, vh, st, 0);
  for (let i = start; i < end; i++) order.push(i);
  if (!above) order.reverse(); // focus was below: prefer the lowest visible row
  for (const i of order) if (focusable[i] && full(i)) return i;
  for (const i of order) if (focusable[i] && part(i)) return i;
  return index;
}

export interface SyncInput {
  model: Model;
  focusedKey: string | null;
  scrollTop: number;
}

export interface SyncResult {
  scrollTop: number;
  focusedKey: string | null;
}

/**
 * Reconcile after items, viewport or focus changed. `prev` is the model and
 * focus from the last sync (null on first render).
 *   1. Anchor: if the focused row (else the top visible row) exists in both
 *      models, shift scrollTop by how far its top moved, so rows added or
 *      removed above it do not move it on screen.
 *   2. Lost focus: if the focused key vanished, focus the focusable item now
 *      at its old index (or the nearest one).
 *   3. Reveal: scroll the focused row fully into view.
 */
export function sync(prev: { model: Model; focusedKey: string | null } | null, next: SyncInput): SyncResult {
  const { model } = next;
  const total = totalHeight(model.offsets);
  let st = clampScroll(next.scrollTop, total, model.viewportHeight);
  let focusIndex = next.focusedKey === null ? -1 : model.keys.indexOf(next.focusedKey);
  if (prev) {
    const pm = prev.model;
    const pst = clampScroll(next.scrollTop, totalHeight(pm.offsets), pm.viewportHeight);
    const anchorKey =
      prev.focusedKey !== null && pm.keys.includes(prev.focusedKey)
        ? prev.focusedKey
        : pm.keys[indexAt(pm.offsets, pst)];
    if (anchorKey !== undefined) {
      const was = pm.keys.indexOf(anchorKey);
      const now = model.keys.indexOf(anchorKey);
      if (was >= 0 && now >= 0) st = clampScroll(pst + model.offsets[now] - pm.offsets[was], total, model.viewportHeight);
    }
    if (next.focusedKey !== null && focusIndex < 0 && next.focusedKey === prev.focusedKey) {
      const was = pm.keys.indexOf(prev.focusedKey);
      const at = Math.min(Math.max(was, 0), model.keys.length - 1);
      focusIndex = at < 0 ? -1 : nearestFocusable(model.focusable, at, 1);
    }
  }
  if (focusIndex >= 0 && !model.focusable[focusIndex]) focusIndex = nearestFocusable(model.focusable, focusIndex, 1);
  if (focusIndex >= 0) st = reveal(model.offsets, focusIndex, model.viewportHeight, st);
  return { scrollTop: st, focusedKey: focusIndex >= 0 ? model.keys[focusIndex] : null };
}

/** After a scroll event: clamp scrollTop and keep focus on a visible row. */
export function onScroll(model: Model, focusedKey: string | null, rawScrollTop: number): SyncResult {
  const st = clampScroll(rawScrollTop, totalHeight(model.offsets), model.viewportHeight);
  const idx = focusedKey === null ? -1 : model.keys.indexOf(focusedKey);
  if (idx < 0) return { scrollTop: st, focusedKey };
  return { scrollTop: st, focusedKey: model.keys[focusInView(model, idx, st)] };
}

/** Key of the item `delta` focusable steps from `focusedKey`; null when nothing is focusable. */
export function moveFocusKey(model: Model, focusedKey: string | null, delta: number): string | null {
  const idx = focusedKey === null ? -1 : model.keys.indexOf(focusedKey);
  const next = moveFocus(model.focusable, idx, delta);
  return next < 0 ? null : model.keys[next];
}

export type ListboxAction = { move: number } | { select: true } | null;

/**
 * Standard listbox keys (WAI-ARIA listbox pattern): arrows move focus one
 * row, Home/End to the ends, Enter/Space select. App shortcuts such as j/k
 * belong to the central keymap, which calls the component's moveFocusBy.
 */
export function listboxKey(key: string, setsize: number): ListboxAction {
  switch (key) {
    case "ArrowDown":
      return { move: 1 };
    case "ArrowUp":
      return { move: -1 };
    case "Home":
      return { move: -Math.max(1, setsize) };
    case "End":
      return { move: Math.max(1, setsize) };
    case "Enter":
    case " ":
      return { select: true };
    default:
      return null;
  }
}

/** DOM-safe, injective id for an option: `prefix-` + hex of the key's UTF-16 units. */
export function optionId(prefix: string, key: string): string {
  let hex = "";
  for (let i = 0; i < key.length; i++) hex += key.charCodeAt(i).toString(16).padStart(4, "0");
  return `${prefix}-${hex}`;
}

/** Section header key. */
export function sectionKey(bucket: Bucket): string {
  return `section:${encodeURIComponent(bucket)}`;
}

/** Row key, unique per section: the same PR in two buckets gets two keys. */
export function rowKey(bucket: Bucket, nodeId: string): string {
  return `row:${encodeURIComponent(bucket)}:${nodeId}`;
}

export type InboxItem =
  | (VirtualItem & { kind: "header"; bucket: Bucket; title: string; count: number; focusable: false })
  | (VirtualItem & { kind: "row"; bucket: Bucket; view: InboxRowView; focusable: true });

/**
 * Flatten inbox sections to list items: a header per section, then its rows
 * unless collapsed. Rows are keyed per section (`rowKey`) and carry the PR's
 * node_id as `id`, so a pinned PR shown in Pinned and in its own bucket is
 * two rows with one selection identity.
 */
export function inboxItems(
  sections: readonly InboxSection[],
  heights: { row: number; header: number },
): InboxItem[] {
  const out: InboxItem[] = [];
  for (const s of sections) {
    out.push({ kind: "header", key: sectionKey(s.bucket), height: heights.header, focusable: false, bucket: s.bucket, title: s.title, count: s.count });
    if (s.collapsed) continue;
    for (const view of s.rows) {
      out.push({ kind: "row", key: rowKey(s.bucket, view.row.node_id), id: view.row.node_id, height: heights.row, focusable: true, bucket: s.bucket, view });
    }
  }
  return out;
}
