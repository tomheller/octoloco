#!/usr/bin/env node
// Usage: node scripts/release-notes.mjs 0.2.0 [--prepend]
// Prints the changelog section for a version built from the commits since the
// previous tag; with --prepend it also writes it into CHANGELOG.md.
// A section already written into CHANGELOG.md by hand is kept as it is.
// With --from-changelog it prints the existing section instead (used by CI).
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { assertVersion, renderSection, sectionOf } from "./release-lib.mjs";

const args = process.argv.slice(2);
const version = assertVersion((args.find((a) => !a.startsWith("--")) ?? "").replace(/^v/, ""));
const changelog = existsSync("CHANGELOG.md") ? readFileSync("CHANGELOG.md", "utf8") : "";

if (args.includes("--from-changelog")) {
  const s = sectionOf(changelog, version);
  if (!s) {
    console.error(`CHANGELOG.md has no section for v${version}`);
    process.exit(1);
  }
  process.stdout.write(s);
  process.exit(0);
}

const written = sectionOf(changelog, version);
if (written) {
  process.stdout.write(written);
  process.exit(0);
}

const git = (...a) => execFileSync("git", a, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
let last = "";
try {
  last = git("describe", "--tags", "--abbrev=0", "--match", "v[0-9]*");
} catch {
  /* no earlier tag: the whole history */
}
const subjects = git("log", "--no-merges", "--format=%s", last ? `${last}..HEAD` : "HEAD").split("\n").filter(Boolean);
const section = renderSection(version, new Date().toISOString().slice(0, 10), subjects);
process.stdout.write(section);
if (args.includes("--prepend")) {
  const head = "# Changelog\n\n";
  const rest = changelog.startsWith(head) ? changelog.slice(head.length) : changelog;
  writeFileSync("CHANGELOG.md", `${head}${section}\n${rest}`.trimEnd() + "\n");
}
