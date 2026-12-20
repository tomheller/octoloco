#!/usr/bin/env node
// `pnpm dev:seed [--reset]`: runs the real app (Rust commands, SQLite) against
// a seeded local database in .dev-data, with background sync off, so nothing
// is read from or written to GitHub and your own database is not touched.
// `--reset` starts over with fresh data (times are relative to now).
import { spawnSync } from "node:child_process";
import { existsSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { planDevSeed } from "./dev-seed-lib.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const dbFile = (dir) => path.join(dir, "octoloco.db");
const first = planDevSeed({ args: process.argv.slice(2), root, dbExists: false });
const plan = planDevSeed({ args: process.argv.slice(2), root, dbExists: existsSync(dbFile(first.dir)) });

if (plan.seed) {
  rmSync(plan.dir, { recursive: true, force: true });
  console.log(`Seeding ${plan.dir} ...`);
  const r = spawnSync(
    "cargo",
    ["run", "--quiet", "--manifest-path", path.join(root, "src-tauri", "Cargo.toml"), "--example", "seed", "--", plan.dir],
    { stdio: "inherit", cwd: root },
  );
  if (r.status !== 0) process.exit(r.status ?? 1);
} else {
  console.log(`Using the existing ${plan.dir} (pass --reset for fresh data).`);
}
console.log("Starting the app on the seeded data; background sync is off.");
const app = spawnSync("pnpm", ["tauri", "dev"], {
  stdio: "inherit",
  cwd: root,
  shell: process.platform === "win32",
  env: { ...process.env, ...plan.env },
});
process.exit(app.status ?? 0);
