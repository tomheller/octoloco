// Blocks a PR only moved (U72), as marks on the lines of one file. Pure.
import type { LineSpot, MovedBlock } from "../bindings";

export interface MoveMark {
  /** The first line of the block, counted from 1. */
  start: LineSpot;
  count: number;
  /** What to say at that line; empty when the other side says it. */
  text: string;
  /** Where the other end is, to go there. */
  to: { path: string; spot: LineSpot } | null;
}

export function movesIn(blocks: readonly MovedBlock[], path: string): MoveMark[] {
  const out: MoveMark[] = [];
  for (const b of blocks) {
    const spacing = b.in_place && b.reindented;
    const mark = (old: boolean) => {
      const [here, there] = old ? [b.from, b.to] : [b.to, b.from];
      if (here.path !== path) return;
      const place = there.path === path ? `line ${there.line}` : `${there.path.split("/").pop()}:${there.line}`;
      out.push({
        start: { old, line: here.line },
        count: b.count,
        text: spacing ? (old ? "" : "Only the spacing changed") : `Moved ${old ? "to" : "from"} ${place}${b.reindented ? ", spacing changed" : ""}`,
        to: spacing ? null : { path: there.path, spot: { old: !old, line: there.line } },
      });
    };
    mark(true);
    mark(false);
  }
  return out;
}

/** The mark a changed line is in. */
export const moveAt = (marks: readonly MoveMark[], old: boolean, line: number): MoveMark | undefined =>
  marks.find((m) => m.start.old === old && line >= m.start.line && line < m.start.line + m.count);
