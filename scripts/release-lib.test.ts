// The release scripts' pure helpers: version files and changelog text.
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
// @ts-expect-error plain ESM script without types
import * as lib from "./release-lib.mjs";

function tree(versions: { tauri: string; pkg: string; cargo: string; lock: string }) {
  const root = mkdtempSync(join(tmpdir(), "relv-"));
  mkdirSync(join(root, "src-tauri"));
  writeFileSync(join(root, "src-tauri/tauri.conf.json"), `{\n  "productName": "X",\n  "version": "${versions.tauri}"\n}\n`);
  writeFileSync(join(root, "package.json"), `{\n  "name": "x",\n  "version": "${versions.pkg}",\n  "dependencies": { "a": "1.0.0" }\n}\n`);
  writeFileSync(join(root, "src-tauri/Cargo.toml"), `[package]\nname = "octoloco"\nversion = "${versions.cargo}"\nedition = "2024"\n\n[dependencies]\nserde = { version = "1" }\n`);
  writeFileSync(join(root, "src-tauri/Cargo.lock"), `[[package]]\nname = "other"\nversion = "9.9.9"\n\n[[package]]\nname = "octoloco"\nversion = "${versions.lock}"\n`);
  return root;
}
const same = (v: string) => ({ tauri: v, pkg: v, cargo: v, lock: v });

describe("versions", () => {
  it("accepts releases and pre-releases only", () => {
    for (const ok of ["0.1.0", "1.20.3", "0.2.0-beta.1"]) expect(lib.VERSION_RE.test(ok)).toBe(true);
    for (const bad of ["1.2", "v1.2.3", "1.2.3.4", "latest", ""]) expect(lib.VERSION_RE.test(bad)).toBe(false);
  });

  it("writes one version into all four files and touches nothing else", () => {
    const root = tree(same("0.1.0"));
    lib.writeVersion("0.2.0-beta.1", root);
    expect(lib.checkVersions(root)).toBe("0.2.0-beta.1");
    expect(readFileSync(join(root, "package.json"), "utf8")).toContain('"a": "1.0.0"');
    expect(readFileSync(join(root, "src-tauri/Cargo.toml"), "utf8")).toContain('serde = { version = "1" }');
    expect(readFileSync(join(root, "src-tauri/Cargo.lock"), "utf8")).toContain('name = "other"\nversion = "9.9.9"');
  });

  it("reports which file disagrees, and a tag mismatch", () => {
    const root = tree({ ...same("0.2.0"), pkg: "0.1.0" });
    expect(() => lib.checkVersions(root)).toThrow(/package\.json: 0\.1\.0/);
    expect(() => lib.checkVersions(tree(same("0.2.0")), "0.3.0")).toThrow(/expected 0\.3\.0/);
    expect(lib.checkVersions(tree(same("0.2.0")), "0.2.0")).toBe("0.2.0");
  });
});

describe("changelog", () => {
  const subjects = [
    "feat(inbox): BEHIND_BASE reason",
    "fix(teams): fetch my teams per account",
    "docs: release plan",
    "chore(release): v0.1.0",
    "feat: plain feature",
    "refactor(ui): tidy",
    "not a conventional commit",
  ];

  it("keeps features and fixes, drops the rest", () => {
    const g = lib.groupCommits(subjects);
    expect(g.feat).toEqual(["**inbox:** BEHIND_BASE reason", "plain feature"]);
    expect(g.fix).toEqual(["**teams:** fetch my teams per account"]);
  });

  it("renders a section and finds it again", () => {
    const section = lib.renderSection("0.2.0", "2026-12-20", subjects);
    expect(section).toMatch(/^## v0\.2\.0 \(2026-12-20\)\n\n### Features\n\n- \*\*inbox:\*\*/);
    const log = `# Changelog\n\n${section}\n## v0.1.0 (2026-11-01)\n\nold\n`;
    expect(lib.sectionOf(log, "0.2.0")).toBe(section);
    expect(lib.sectionOf(log, "0.1.0")).toBe("## v0.1.0 (2026-11-01)\n\nold\n");
    expect(lib.sectionOf(log, "9.9.9")).toBeNull();
  });

  it("says so when nothing user-facing changed", () => {
    expect(lib.renderSection("0.2.1", "2026-12-21", ["chore: x"])).toContain("Maintenance and internal changes.");
  });
});

describe("update feed", () => {
  const ok = { "linux-x86_64": { url: "http://localhost:8765/a.AppImage", signature: "SIG" } };

  it("builds the latest.json shape the updater reads", () => {
    const feed = lib.updateFeed({ version: "0.2.1", notes: "n", date: Date.UTC(2026, 11, 20), platforms: ok });
    expect(feed).toEqual({ version: "0.2.1", notes: "n", pub_date: "2026-12-20T00:00:00.000Z", platforms: ok });
  });

  it("rejects missing signatures, unknown platforms and bad versions", () => {
    const d = Date.now();
    expect(() => lib.updateFeed({ version: "0.2.1", date: d, platforms: { "linux-x86_64": { url: "u", signature: "" } } })).toThrow(/signature/);
    expect(() => lib.updateFeed({ version: "0.2.1", date: d, platforms: { "plan9-x86_64": { url: "u", signature: "s" } } })).toThrow(/unknown platform/);
    expect(() => lib.updateFeed({ version: "x", date: d, platforms: ok })).toThrow(/not a version/);
    expect(() => lib.updateFeed({ version: "0.2.1", date: d, platforms: {} })).toThrow(/no platforms/);
  });
});
