import { describe, expect, it } from "vitest";
import type { MapBranch_Serialize } from "../bindings";
import { lanesIn, mapRows } from "./mapLayout";

const pr = (n: number, over: object = {}) => ({ node_id: `PR_${n}`, number: n, title: `T${n}`, url: "", author: "ann", mine: false, draft: false, needs_me: null, conflict: false, ci_failing: false, approved: false, ...over });
const B = (n: number, parent: number | null, back: number | null, over: object = {}): MapBranch_Serialize => ({
  id: `pr:${n}`, name: `b${n}`, pr: pr(n), old_pr: null, base_only: false, parent: parent === null ? null : `pr:${parent}`, ahead: 1, behind: 0, steps_back: back, folder: null, in_clone: false, ...over,
});
const keys = (bs: MapBranch_Serialize[], show?: "needs") => mapRows(bs, show).map((r) => r.key);

describe("the branch map's rows (U77)", () => {
  it("puts branches by how far back they left, a stack's lowest at the bottom", () => {
    const rows = mapRows([B(4, null, 9), B(2, 1, null), B(1, null, 3), B(3, 2, null), B(5, null, 0)]);
    expect(rows.map((r) => r.key)).toEqual(["main", "pr:5", "gap:3", "pr:3", "pr:2", "pr:1", "gap:9", "pr:4"]);
    expect(rows.filter((r) => r.kind === "gap").map((r) => r.changes)).toEqual([3, 6]);
    expect(lanesIn(rows)).toBe(2);
    // Only the lowest joins the default branch.
    const joins = rows.filter((r) => r.lines.some((l) => l.from[0] === 1 && l.to[0] === 0)).map((r) => r.key);
    expect(joins).toEqual(["pr:5", "pr:1", "pr:4"]);
  });

  it("gives PRs on the same PR a lane each, passing what is between", () => {
    const rows = mapRows([B(1, null, 0), B(2, 1, null), B(3, 1, null), B(4, 2, null)]);
    expect(rows.map((r) => r.key)).toEqual(["main", "pr:3", "pr:4", "pr:2", "pr:1"]);
    expect(rows.map((r) => (r.kind === "branch" ? r.lane : 0))).toEqual([0, 2, 1, 1, 1]);
    for (const i of [2, 3]) expect(rows[i].lines).toContainEqual({ from: [2, 0], to: [2, 2] });
    expect(rows[4].lines).toContainEqual({ from: [2, 0], to: [1, 1] });
  });

  it("keeps what a match builds on when narrowed", () => {
    const bs = [B(1, null, 2), B(2, 1, null, { pr: pr(2, { needs_me: "MENTIONED" }) }), B(3, null, 5)];
    expect(keys(bs, "needs")).toEqual(["main", "gap:2", "pr:2", "pr:1"]);
    expect(mapRows(bs, "needs").filter((r) => r.kind === "branch" && r.quiet).map((r) => r.key)).toEqual(["pr:1"]);
    expect(mapRows([])).toEqual([{ key: "main", kind: "main", lines: [] }]);
  });
});
