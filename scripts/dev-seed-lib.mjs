// What `pnpm dev:seed` does, as data so it can be tested: whether to (re)seed
// a development database and the environment the app is started with.
import path from "node:path";

/** The folder holding the seeded database, inside the repo and git-ignored. */
export const SEED_DIR = ".dev-data";

/**
 * @param {{ args: string[]; root: string; dbExists: boolean }} input
 * @returns {{ dir: string; seed: boolean; reset: boolean; env: Record<string, string> }}
 */
export function planDevSeed({ args, root, dbExists }) {
  const reset = args.includes("--reset");
  const dir = path.join(root, SEED_DIR);
  return {
    dir,
    reset,
    // Seed when asked to start over or when there is no database yet; keep
    // the existing one otherwise, so what you marked done last time stays.
    seed: reset || !dbExists,
    env: {
      OCTOLOCO_DATA_DIR: dir,
      // No background sync: the seed is not mixed with live GitHub data.
      OCTOLOCO_NO_SYNC: "1",
    },
  };
}
