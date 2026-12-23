// Turns the changed stretches of a file (from Rust) into the rows a diff view
// shows, unified or side by side, with long unchanged parts folded. Pure.
import type { DiffChange } from "../bindings";

export type Mode = "unified" | "split";
/** Unchanged lines kept around each change. */
export const CONTEXT = 3;

/** One side of a row: a line counted from 0. */
export type Row =
  | { t: "gap"; id: number; count: number }
  | { t: "same"; old: number; new: number }
  /** A changed line. Unified rows have one side; split rows may have both. */
  | { t: "change"; change: number; first: boolean; old: number | null; new: number | null };

/** Text as lines, without the empty one after a final newline or any CR. */
export function lines(text: string): string[] {
  if (text === "") return [];
  const out = text.split("\n");
  if (out[out.length - 1] === "") out.pop();
  return out.map((l) => (l.endsWith("\r") ? l.slice(0, -1) : l));
}

/** `open` holds the ids of the folded parts the user opened, or "all". */
export function buildRows(changes: readonly DiffChange[], oldLines: number, mode: Mode, open: ReadonlySet<number> | "all"): Row[] {
  const rows: Row[] = [];
  let o = 0;
  let n = 0;
  const same = (count: number, gap: number, isFirst: boolean, isLast: boolean) => {
    const head = isFirst ? 0 : CONTEXT;
    const tail = isLast ? 0 : CONTEXT;
    const hidden = count - head - tail;
    // Folding a single line would save nothing.
    const fold = hidden > 1 && open !== "all" && !open.has(gap);
    for (let i = 0; i < count; i++) {
      if (fold && i === head) {
        rows.push({ t: "gap", id: gap, count: hidden });
        i += hidden - 1;
      } else rows.push({ t: "same", old: o + i, new: n + i });
    }
    o += count;
    n += count;
  };
  changes.forEach((c, i) => {
    same(c.old_start - o, i, i === 0, false);
    if (mode === "split") {
      for (let k = 0; k < Math.max(c.old_count, c.new_count); k++)
        rows.push({ t: "change", change: i, first: k === 0, old: k < c.old_count ? o + k : null, new: k < c.new_count ? n + k : null });
    } else {
      for (let k = 0; k < c.old_count; k++) rows.push({ t: "change", change: i, first: k === 0, old: o + k, new: null });
      for (let k = 0; k < c.new_count; k++) rows.push({ t: "change", change: i, first: k === 0 && c.old_count === 0, old: null, new: n + k });
    }
    o += c.old_count;
    n += c.new_count;
  });
  if (oldLines > o) same(oldLines - o, changes.length, changes.length === 0, true);
  return rows;
}

/**
 * The part that differs between two versions of a line, as [start, end) on
 * each side; null when they have too little in common for it to help.
 */
export function wordDiff(a: string, b: string): { old: [number, number]; new: [number, number] } | null {
  const max = Math.min(a.length, b.length);
  let start = 0;
  while (start < max && a[start] === b[start]) start++;
  // Never cut an emoji (two code units) in half.
  if (start > 0 && /[\uD800-\uDBFF]/.test(a[start - 1])) start--;
  let end = 0;
  while (end < max - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  if (end > 0 && /[\uDC00-\uDFFF]/.test(a[a.length - end])) end--;
  const shared = a.slice(0, start).trim().length + a.slice(a.length - end).trim().length;
  if (a === b || shared * 3 < Math.min(a.trim().length, b.trim().length)) return null;
  return { old: [start, a.length - end], new: [start, b.length - end] };
}

/** For each changed line with a counterpart, the part that differs. */
export function wordMarks(changes: readonly DiffChange[], oldText: readonly string[], newText: readonly string[]) {
  const marks = { old: new Map<number, [number, number]>(), new: new Map<number, [number, number]>() };
  for (const c of changes) {
    // With uneven sides, line k is rarely the new version of line k.
    if (c.old_count !== c.new_count) continue;
    for (let k = 0; k < c.old_count; k++) {
      const d = wordDiff(oldText[c.old_start + k] ?? "", newText[c.new_start + k] ?? "");
      if (!d) continue;
      marks.old.set(c.old_start + k, d.old);
      marks.new.set(c.new_start + k, d.new);
    }
  }
  return marks;
}
