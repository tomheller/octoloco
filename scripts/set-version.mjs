#!/usr/bin/env node
// Usage: node scripts/set-version.mjs 0.2.0     write the version everywhere
//        node scripts/set-version.mjs --check [v0.2.0]   fail unless all agree (and match the tag)
import { assertVersion, checkVersions, writeVersion } from "./release-lib.mjs";

const [a, b] = process.argv.slice(2);
try {
  if (a === "--check") {
    const v = checkVersions(".", b ? assertVersion(b.replace(/^v/, "")) : undefined);
    console.log(`all version files say ${v}`);
  } else if (a) {
    writeVersion(assertVersion(a.replace(/^v/, "")));
    console.log(`version set to ${a.replace(/^v/, "")}`);
  } else {
    console.error("usage: set-version.mjs X.Y.Z | --check [vX.Y.Z]");
    process.exit(2);
  }
} catch (e) {
  console.error(e.message);
  process.exit(1);
}
