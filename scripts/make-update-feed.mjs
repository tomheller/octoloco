#!/usr/bin/env node
// Builds a latest.json for testing the updater against a local server.
//
//   node scripts/make-update-feed.mjs --version 0.2.1 --platform linux-x86_64 \
//     --bundle src-tauri/target/release/bundle/appimage/Octoloco_0.2.1_amd64.AppImage \
//     --base http://localhost:8765 [--notes CHANGELOG-section.md] > feed/latest.json
//
// The bundle's signature is read from "<bundle>.sig" (written by `tauri build`
// when TAURI_SIGNING_PRIVATE_KEY is set). Copy the bundle next to latest.json
// and serve the folder; see docs/release-checklist.md.
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { updateFeed } from "./release-lib.mjs";

const args = Object.fromEntries(
  process.argv
    .slice(2)
    .reduce((acc, a, i, all) => (a.startsWith("--") ? [...acc, [a.slice(2), all[i + 1]]] : acc), []),
);
try {
  for (const k of ["version", "platform", "bundle", "base"]) if (!args[k]) throw new Error(`--${k} is required`);
  const feed = updateFeed({
    version: args.version,
    notes: args.notes ? readFileSync(args.notes, "utf8") : "",
    date: Date.now(),
    platforms: {
      [args.platform]: {
        url: `${args.base.replace(/\/$/, "")}/${basename(args.bundle)}`,
        signature: readFileSync(`${args.bundle}.sig`, "utf8").trim(),
      },
    },
  });
  console.log(JSON.stringify(feed, null, 2));
} catch (e) {
  console.error(e.message);
  process.exit(1);
}
