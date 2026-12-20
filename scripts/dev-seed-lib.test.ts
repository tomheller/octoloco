// `pnpm dev:seed` plans: seed when there is no database or --reset, keep an
// existing one, and always point the app at the seed with sync off.
import path from "node:path";
import { describe, expect, it } from "vitest";
// @ts-expect-error plain .mjs module without types
import { SEED_DIR, planDevSeed } from "./dev-seed-lib.mjs";

const root = path.join("/", "repo");

describe("planDevSeed", () => {
  it("seeds when there is no database yet", () => {
    const p = planDevSeed({ args: [], root, dbExists: false });
    expect(p.seed).toBe(true);
    expect(p.reset).toBe(false);
  });

  it("keeps an existing database unless --reset", () => {
    expect(planDevSeed({ args: [], root, dbExists: true }).seed).toBe(false);
    const r = planDevSeed({ args: ["--reset"], root, dbExists: true });
    expect(r.seed).toBe(true);
    expect(r.reset).toBe(true);
  });

  it("points the app at the git-ignored seed folder with sync off", () => {
    const p = planDevSeed({ args: [], root, dbExists: true });
    expect(p.dir).toBe(path.join(root, SEED_DIR));
    expect(p.env).toEqual({ OCTOLOCO_DATA_DIR: p.dir, OCTOLOCO_NO_SYNC: "1" });
  });

  it("the seed folder is ignored by git", async () => {
    const { readFileSync } = await import("node:fs");
    expect(readFileSync(".gitignore", "utf8").split("\n")).toContain(`${SEED_DIR}/`);
  });
});
