// Where everything on the branch map goes (U77). Pure. Read from the top: the
// default branch, then the branches by how far back they left it; a stack has
// its newest PR on top and its lowest at the bottom, where it joins the line.
import type { MapBranch_Serialize } from "../bindings";

export type MapShow = "all" | "needs" | "mine" | "local";

/** A line in one row: from the top (0), middle (1) or bottom (2) of a lane to the same of another. */
export interface Line {
  from: [lane: number, y: 0 | 1 | 2];
  to: [lane: number, y: 0 | 1 | 2];
}
export type MapRow =
  | { key: string; kind: "main"; lines: Line[] }
  /** `changes` on the default branch since the row above. */
  | { key: string; kind: "gap"; changes: number; lines: Line[] }
  | { key: string; kind: "branch"; branch: MapBranch_Serialize; lane: number; /** Only here because one that matches builds on it. */ quiet: boolean; lines: Line[] };

const MATCH: Record<MapShow, (b: MapBranch_Serialize) => boolean> = {
  all: () => true,
  needs: (b) => !!b.pr?.needs_me,
  mine: (b) => !!b.pr?.mine || (!b.pr && !b.base_only),
  local: (b) => b.folder !== null || (!b.pr && !b.base_only),
};

export function countOf(branches: readonly MapBranch_Serialize[], show: MapShow): number {
  return branches.filter((b) => !b.base_only && MATCH[show](b)).length;
}

export function mapRows(branches: readonly MapBranch_Serialize[], show: MapShow = "all"): MapRow[] {
  const byId = new Map(branches.map((b) => [b.id, b]));
  const match = new Set(branches.filter((b) => !b.base_only && MATCH[show](b)).map((b) => b.id));
  // What a match builds on stays, or the match would hang in the air.
  const shown = new Set(match);
  for (const id of match) {
    let at = byId.get(id)?.parent;
    while (at && byId.has(at) && !shown.has(at)) {
      shown.add(at);
      at = byId.get(at)?.parent;
    }
  }
  const children = new Map<string, MapBranch_Serialize[]>();
  const roots: MapBranch_Serialize[] = [];
  for (const b of branches) {
    if (!shown.has(b.id)) continue;
    if (b.parent && shown.has(b.parent)) children.set(b.parent, [...(children.get(b.parent) ?? []), b]);
    else roots.push(b);
  }

  const rows: MapRow[] = [{ key: "main", kind: "main", lines: [] }];
  /** Puts down everything on `b`, then `b`; says how many lanes that took. */
  const put = (b: MapBranch_Serialize, lane: number): number => {
    const on = [...(children.get(b.id) ?? [])].sort((x, y) => (x.pr?.number ?? 0) - (y.pr?.number ?? 0));
    // The first goes straight up, the others beside it.
    let width = 0;
    const lanes = on.map((c) => {
      const at = lane + width;
      width += lanesOf(c);
      return at;
    });
    const tops: { row: number; lane: number }[] = [];
    for (let i = on.length - 1; i >= 0; i--) {
      put(on[i], lanes[i]);
      tops.push({ row: rows.length - 1, lane: lanes[i] });
    }
    const here = rows.length;
    rows.push({ key: b.id, kind: "branch", branch: b, lane, quiet: !match.has(b.id), lines: [] });
    for (const t of tops) {
      rows[t.row].lines.push({ from: [t.lane, 1], to: [t.lane, 2] });
      for (let r = t.row + 1; r < here; r++) rows[r].lines.push({ from: [t.lane, 0], to: [t.lane, 2] });
      rows[here].lines.push({ from: [t.lane, 0], to: [lane, 1] });
    }
    return width;
  };
  const lanesOf = (b: MapBranch_Serialize): number =>
    Math.max(1, (children.get(b.id) ?? []).reduce((n, c) => n + lanesOf(c), 0));

  // Those with an unknown place come first: they need a look, not a guess.
  const back = (b: MapBranch_Serialize) => b.steps_back ?? 0;
  let at = 0;
  for (const b of [...roots].sort((x, y) => back(x) - back(y))) {
    if (back(b) > at) {
      rows.push({ key: `gap:${back(b)}`, kind: "gap", changes: back(b) - at, lines: [] });
      at = back(b);
    }
    put(b, 1);
    rows[rows.length - 1].lines.push({ from: [1, 1], to: [0, 2] });
  }
  // The default branch runs down the left, from its row on.
  rows.forEach((r, i) => {
    if (i === rows.length - 1 && r.kind === "main") return;
    r.lines.unshift({ from: [0, r.kind === "main" ? 1 : 0], to: [0, 2] });
  });
  return rows;
}

export const lanesIn = (rows: readonly MapRow[]) =>
  1 + rows.reduce((n, r) => r.lines.reduce((m, l) => Math.max(m, l.from[0], l.to[0]), Math.max(n, r.kind === "branch" ? r.lane : 0)), 0);

/** Where a line runs in a row `h` high, with lanes `w` wide. */
export function linePath(l: Line, w: number, h: number): string {
  const x = (lane: number) => lane * w + w / 2;
  const y = (v: number) => (v * h) / 2;
  const [x1, y1, x2, y2] = [x(l.from[0]), y(l.from[1]), x(l.to[0]), y(l.to[1])];
  if (x1 === x2) return `M${x1} ${y1}V${y2}`;
  const mid = (y1 + y2) / 2;
  return `M${x1} ${y1}C${x1} ${mid} ${x2} ${mid} ${x2} ${y2}`;
}
