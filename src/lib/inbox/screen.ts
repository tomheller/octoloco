// Inbox screen loader / store (U1, U3, U6; #73).
//
// Pure TS, no Svelte: it loads `inbox_list` for each of the four buckets and
// `inbox_counts` through the Api wrapper (database only; it never starts gh
// or touches the network itself) and keeps one state object:
//
//   - "loading": the first load is in flight and there is no data yet. This
//     is distinct from an empty inbox, which is "loaded" with empty lists.
//   - "loaded":  every call succeeded; `data` is what they returned.
//   - "error":   a call failed; `error` is its typed code and `data` is the
//     LAST GOOD data (null if no load ever succeeded). A failed refresh never
//     clears or half-replaces good data: a load is applied all or nothing.
//
// Errors are codes only (InboxError, or "Unknown" for anything else) and the
// screen shows them through INBOX_ERROR_MESSAGES, never as raw text.
//
// The store follows the Svelte store contract (subscribe returns an
// unsubscribe and calls back at once), so a component can read it as $store.
// Overlapping refreshes are safe: only the latest one is applied.
//
// Refresh trigger: the app already listens for `sync://done` (App.svelte,
// api.onSyncDone) and calls refresh() from there; this module adds no event
// path of its own.

import type { Api, Result } from "../api";
import type { Bucket, InboxError, InboxRow_Serialize, InboxTally } from "../bindings";
import { SECTION_ORDER } from "./viewModel";

export type InboxErrorCode = InboxError | "Unknown";

export interface InboxData {
  tally: InboxTally;
  rows: Record<Bucket, InboxRow_Serialize[]>;
}

export interface InboxScreenState {
  status: "loading" | "loaded" | "error";
  /** Last good data; null until a load has succeeded. */
  data: InboxData | null;
  /** Set only when status is "error". */
  error: InboxErrorCode | null;
}

/** What the screen needs from the Api wrapper; nothing else is called. */
export type InboxApi = Pick<Api, "inboxList" | "inboxCounts">;

export interface InboxErrorMessage {
  code: InboxErrorCode;
  title: string;
  body: string;
}

/** One message per code. Never built from backend text. */
export const INBOX_ERROR_MESSAGES: Readonly<Record<InboxErrorCode, Omit<InboxErrorMessage, "code">>> = {
  MissingMe: {
    title: "No GitHub account yet",
    body: "Sign in with gh and run a sync; your inbox fills in after the first sync.",
  },
  Database: {
    title: "Couldn't read the local database",
    body: "The inbox could not be read from disk. It will try again on the next sync.",
  },
  Unknown: {
    title: "Couldn't load the inbox",
    body: "Something went wrong while loading the inbox. It will try again on the next sync.",
  },
};

/** Code-based message for any error value; unknown input maps to "Unknown". */
export function inboxErrorMessage(code: unknown): InboxErrorMessage {
  const c: InboxErrorCode =
    typeof code === "string" && Object.prototype.hasOwnProperty.call(INBOX_ERROR_MESSAGES, code)
      ? (code as InboxErrorCode)
      : "Unknown";
  return { code: c, ...INBOX_ERROR_MESSAGES[c] };
}

export const INITIAL_INBOX_STATE: InboxScreenState = { status: "loading", data: null, error: null };

function okOf<T>(r: unknown): { ok: T } | null {
  return typeof r === "object" && r !== null && "ok" in r ? (r as { ok: T }) : null;
}

function errorOf(r: unknown): InboxErrorCode {
  const e = typeof r === "object" && r !== null && "error" in r ? (r as { error: unknown }).error : undefined;
  return inboxErrorMessage(e).code;
}

function validTally(t: unknown): t is InboxTally {
  if (typeof t !== "object" || t === null) return false;
  const o = t as Record<string, unknown>;
  return ["needs_me", "pinned", "waiting", "done"].every((k) => typeof o[k] === "number");
}

/**
 * One load: every bucket plus the tally. All or nothing: any failed or
 * malformed result yields that error and no data.
 */
export async function loadInbox(api: InboxApi): Promise<Result<InboxData, InboxError>> {
  let settled: PromiseSettledResult<unknown>[];
  try {
    settled = await Promise.allSettled([
      ...SECTION_ORDER.map((b) => api.inboxList(b, null)),
      api.inboxCounts(),
    ]);
  } catch {
    return { error: "Unknown" };
  }
  const results = settled.map((s) => (s.status === "fulfilled" ? s.value : { error: "Unknown" }));
  const rows = {} as Record<Bucket, InboxRow_Serialize[]>;
  for (let i = 0; i < SECTION_ORDER.length; i++) {
    const ok = okOf<unknown>(results[i]);
    if (!ok) return { error: errorOf(results[i]) };
    if (!Array.isArray(ok.ok)) return { error: "Unknown" };
    rows[SECTION_ORDER[i]] = ok.ok as InboxRow_Serialize[];
  }
  const counts = results[SECTION_ORDER.length];
  const tally = okOf<unknown>(counts);
  if (!tally) return { error: errorOf(counts) };
  if (!validTally(tally.ok)) return { error: "Unknown" };
  return { ok: { tally: tally.ok, rows } };
}

/** Next state after a load: success replaces data; failure keeps the last good data. */
export function applyLoad(prev: InboxScreenState, r: Result<InboxData, InboxError>): InboxScreenState {
  if ("ok" in r) return { status: "loaded", data: r.ok, error: null };
  return { status: "error", data: prev.data, error: inboxErrorMessage(r.error).code };
}

export interface InboxScreen {
  subscribe(fn: (s: InboxScreenState) => void): () => void;
  /** Current state (for tests and non-Svelte callers). */
  readonly state: InboxScreenState;
  /** Loads every bucket and the tally; resolves when applied (or superseded). */
  refresh(): Promise<void>;
}

export function createInboxScreen(api: InboxApi): InboxScreen {
  let state: InboxScreenState = INITIAL_INBOX_STATE;
  const subs = new Set<(s: InboxScreenState) => void>();
  let seq = 0;

  function set(next: InboxScreenState) {
    state = next;
    for (const fn of [...subs]) fn(state);
  }

  return {
    subscribe(fn) {
      subs.add(fn);
      fn(state);
      return () => {
        subs.delete(fn);
      };
    },
    get state() {
      return state;
    },
    async refresh() {
      const mine = ++seq;
      const r = await loadInbox(api);
      if (mine !== seq) return; // a newer refresh started; it wins
      set(applyLoad(state, r));
    },
  };
}
