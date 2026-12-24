// Where a comment sits (U62, U64): naming it, and which lines take one. Pure.
import type { Anchor, Area, DiffChange, LineSpot } from "../bindings";
import type { Row } from "./diff";

export type Lines = { start: LineSpot; end: LineSpot };
export const linesOf = (a: Anchor): Lines | null => (typeof a === "object" && "Lines" in a && a.Lines ? a.Lines : null);
export const areaOf = (a: Anchor): Area | null => (typeof a === "object" && "Area" in a && a.Area ? a.Area : null);

export function placeName(a: Anchor): string {
  const l = linesOf(a);
  if (l) {
    const { start, end } = l;
    if (start.old !== end.old) return `${start.old ? "Old" : "New"} line ${start.line} to ${end.old ? "old" : "new"} line ${end.line}`;
    const word = end.old ? "Old line" : "Line";
    return start.line === end.line ? `${word} ${end.line}` : `${word}s ${start.line} to ${end.line}`;
  }
  const area = areaOf(a);
  if (area) return `Area of the ${area.old ? "old" : "new"} version, ${area.width} × ${area.height} px`;
  return "Whole file";
}

export const sameSpot = (a: LineSpot, b: LineSpot) => a.old === b.old && a.line === b.line;

/** The stretch a line is in, among those GitHub takes comments on; -1 for none. */
export const hunkOf = (hunks: readonly DiffChange[], s: LineSpot) =>
  hunks.findIndex((h) => {
    const [from, count] = s.old ? [h.old_start, h.old_count] : [h.new_start, h.new_count];
    return s.line > from && s.line <= from + count;
  });

/**
 * The line a row stands for when commenting. `old` is the side asked for; an
 * unchanged line is on both, and a unified changed row has only its own.
 */
export function rowSpot(r: Row, old: boolean, split: boolean): LineSpot | null {
  if (r.t === "gap") return null;
  const at = old ? r.old : r.new;
  if (at !== null) return { old, line: at + 1 };
  if (split) return null;
  const other = old ? r.new : r.old;
  return other === null ? null : { old: !old, line: other + 1 };
}

export const rowHas = (r: Row, s: LineSpot) => r.t !== "gap" && (s.old ? r.old : r.new) === s.line - 1;

/** The folded parts (ids as in buildRows) that hold one of these lines. */
export function foldsWith(changes: readonly DiffChange[], spots: readonly LineSpot[]): number[] {
  return spots.map((s) => {
    const i = changes.findIndex((c) => s.line - 1 < (s.old ? c.old_start + c.old_count : c.new_start + c.new_count));
    return i < 0 ? changes.length : i;
  });
}

/** A rectangle between two points of an image, inside it; null when tiny. */
export function dragged(a: [number, number], b: [number, number], w: number, h: number, least: number): Pick<Area, "x" | "y" | "width" | "height"> | null {
  const span = (p: number, q: number, max: number) => {
    const lo = Math.max(0, Math.floor(Math.min(p, q)));
    const hi = Math.min(max, Math.ceil(Math.max(p, q)));
    return [lo, hi - lo];
  };
  if (Math.abs(a[0] - b[0]) < least || Math.abs(a[1] - b[1]) < least) return null;
  const [x, width] = span(a[0], b[0], w);
  const [y, height] = span(a[1], b[1], h);
  return width > 0 && height > 0 ? { x, y, width, height } : null;
}
