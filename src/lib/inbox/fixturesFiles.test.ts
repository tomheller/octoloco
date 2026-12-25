// U9 (item 147): prDetail() carries the changed-files fields with safe
// defaults, overrides win, and the older fields are unchanged. The fields
// are read through a loose view so this file typechecks both before and
// after the generated detail type declares them.
import { describe, expect, it } from "vitest";
import type { PrDetailView_Serialize } from "../bindings";
import { detailFilesDefaults, prDetail, prSummary } from "./fixtures";

type Loose = Record<string, unknown>;
const loose = (d: PrDetailView_Serialize) => d as unknown as Loose;
const over = (o: Loose) => o as unknown as Partial<PrDetailView_Serialize>;

describe("U9 (item 147): prDetail() carries the changed-files fields", () => {
  it("defaults: no files, total unknown, not truncated", () => {
    const d = loose(prDetail());
    expect(d.files).toEqual([]);
    expect(d.files_total).toBeNull();
    expect(d.files_truncated).toBe(false);
  });

  it("each override wins over its default and leaves the others", () => {
    const file = { path: "src/a.ts", additions: 3, deletions: 1 };
    expect(loose(prDetail(over({ files: [file] }))).files).toEqual([file]);
    const t = loose(prDetail(over({ files_total: 120 })));
    expect(t.files_total).toBe(120);
    expect(t.files).toEqual([]);
    const tr = loose(prDetail(over({ files_truncated: true })));
    expect(tr.files_truncated).toBe(true);
    expect(tr.files_total).toBeNull();
  });

  it("the older fields are unchanged", () => {
    const d = prDetail();
    expect(d.summary).toEqual(prSummary());
    expect([d.reviews, d.threads, d.comments, d.check_runs, d.events]).toEqual([[], [], [], [], []]);
    expect(Object.keys(d).sort()).toEqual(
      ["check_runs", "comments", "events", "files", "files_total", "files_truncated", "reasons", "reviews", "summary", "talk", "threads", "threads_total"],
    );
    expect(prDetail({ reviews: [] }).summary.node_id).toBe("PR_D");
  });

  it("each call gets its own files list", () => {
    const a = loose(prDetail());
    (a.files as unknown[]).push("x");
    expect(loose(prDetail()).files).toEqual([]);
    expect(detailFilesDefaults().files).toEqual([]);
  });
});
