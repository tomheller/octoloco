// Viewed store (U11; #89): "Changed since you last looked" per PR.
//
// Keeps, per PR node id, `last_viewed_at` (ISO time) and `last_viewed_sha`
// (the head sha when the pane was last focused), the two pr_local columns
// the schema reserves for this. Focusing the detail pane calls markViewed;
// newCommitsSince counts the commits after last_viewed_sha.
//
// Persistence is a port (`persist`), so the store stays pure and testable;
// the app's store persists through `saveViewed`, which calls the
// mark_pr_viewed backend command (#95). Nothing here throws: a failing clock
// or persist leaves the store usable.

import { commands } from "../bindings";

export interface ViewedEntry {
  /** ISO-8601 time the detail pane was last focused. */
  last_viewed_at: string;
  /** Head sha at that time; null when the head was not known. */
  last_viewed_sha: string | null;
}

export type ViewedState = Readonly<Record<string, ViewedEntry>>;

export interface ViewedStoreOptions {
  /** Clock in ms since epoch; defaults to Date.now. */
  now?: () => number;
  /** Called after each change, e.g. to write pr_local; failures are ignored. */
  persist?: (nodeId: string, entry: ViewedEntry) => unknown;
  /** Entries already stored (e.g. read from pr_local). */
  initial?: Record<string, unknown> | null;
}

export interface ViewedStore {
  /** Svelte store contract: called now and after every change. */
  subscribe(run: (state: ViewedState) => void): () => void;
  get(nodeId: string): ViewedEntry | null;
  /** Records that the PR's detail pane was focused at `now` with this head. */
  markViewed(nodeId: unknown, headSha?: unknown): ViewedEntry | null;
  /** Replaces the state with stored entries (invalid ones are dropped). */
  load(entries: Record<string, unknown> | null | undefined): void;
}

const SHA = /^[0-9a-f]{7,64}$/i;

/** A git sha in lower case, or null. */
export function normSha(v: unknown): string | null {
  return typeof v === "string" && SHA.test(v) ? v.toLowerCase() : null;
}

function isoAt(ms: unknown): string | null {
  if (typeof ms !== "number" || !Number.isFinite(ms)) return null;
  const d = new Date(ms);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

function entryOf(v: unknown): ViewedEntry | null {
  if (typeof v !== "object" || v === null) return null;
  const e = v as Record<string, unknown>;
  if (typeof e.last_viewed_at !== "string" || Number.isNaN(Date.parse(e.last_viewed_at))) return null;
  return { last_viewed_at: e.last_viewed_at, last_viewed_sha: normSha(e.last_viewed_sha) };
}

function validId(v: unknown): v is string {
  return typeof v === "string" && v.trim() !== "";
}

export function createViewedStore(opts: ViewedStoreOptions = {}): ViewedStore {
  const clock = typeof opts.now === "function" ? opts.now : () => Date.now();
  let state: Record<string, ViewedEntry> = {};
  const subs = new Set<(s: ViewedState) => void>();

  const emit = () => {
    const snap = Object.freeze({ ...state });
    for (const run of [...subs]) {
      try {
        run(snap);
      } catch {
        // a broken subscriber never stops the others
      }
    }
  };

  const load = (entries: Record<string, unknown> | null | undefined) => {
    const next: Record<string, ViewedEntry> = {};
    if (typeof entries === "object" && entries !== null) {
      for (const [id, v] of Object.entries(entries)) {
        const e = entryOf(v);
        if (validId(id) && e) next[id] = e;
      }
    }
    state = next;
    emit();
  };

  if (opts.initial) load(opts.initial);

  return {
    subscribe(run) {
      subs.add(run);
      try {
        run(Object.freeze({ ...state }));
      } catch {
        // ignore
      }
      return () => {
        subs.delete(run);
      };
    },
    get(nodeId) {
      return Object.prototype.hasOwnProperty.call(state, nodeId) ? state[nodeId] : null;
    },
    markViewed(nodeId, headSha) {
      if (!validId(nodeId)) return null;
      let at: string | null = null;
      try {
        at = isoAt(clock());
      } catch {
        at = null;
      }
      if (at === null) return null;
      const prev = Object.prototype.hasOwnProperty.call(state, nodeId) ? state[nodeId] : null;
      // An unknown head keeps the sha last seen, so new commits still count from it.
      const sha = normSha(headSha) ?? prev?.last_viewed_sha ?? null;
      const entry: ViewedEntry = { last_viewed_at: at, last_viewed_sha: sha };
      state = { ...state, [nodeId]: entry };
      emit();
      if (typeof opts.persist === "function") {
        try {
          const r = opts.persist(nodeId, entry);
          if (r && typeof (r as Promise<unknown>).catch === "function") (r as Promise<unknown>).catch(() => {});
        } catch {
          // persistence failing leaves the in-memory state in place
        }
      }
      return entry;
    },
    load,
  };
}

/**
 * Commits after `lastViewedSha` in `commits` (the PR's commit shas, oldest
 * first, the head last). Null when the PR was never viewed, or the viewed
 * sha is not in the list (history rewritten or not loaded), so the UI shows
 * no count rather than a wrong one. 0 when the head is the viewed sha.
 */
export function newCommitsSince(commits: readonly unknown[] | null | undefined, lastViewedSha: unknown): number | null {
  const seen = normSha(lastViewedSha);
  if (seen === null || !Array.isArray(commits)) return null;
  const shas = commits.map(normSha);
  const i = shas.lastIndexOf(seen);
  if (i < 0) return null;
  return shas.slice(i + 1).filter((s) => s !== null).length;
}

/**
 * Saves a view through the mark_pr_viewed command (#95). The command needs a
 * head sha, so a view with no known sha is kept in memory only. Never
 * throws or rejects: a failing save leaves the in-memory state as it is.
 */
export async function saveViewed(nodeId: string, entry: ViewedEntry): Promise<void> {
  if (!validId(nodeId) || entry.last_viewed_sha === null) return;
  try {
    await commands.markPrViewed(nodeId, entry.last_viewed_sha);
  } catch {
    // the backend being down never breaks the pane
  }
}

/** The app's viewed store; the detail pane marks into it by default. */
export const viewedStore: ViewedStore = createViewedStore({ persist: saveViewed });
