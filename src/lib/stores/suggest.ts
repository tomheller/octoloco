// Search suggestions (DESIGN.md "Search"): what to offer for the word being
// typed. Pure: the text and the rows the inbox already holds in, a short list
// out. Nothing here talks to the backend; values come from the cached PRs.

import { REASON_CODES } from "./query";

export interface SuggestRow {
  repo_full_name: string;
  author_login?: string | null;
  labels?: readonly string[];
}

export interface Suggestion {
  /** What the word becomes when picked, e.g. "author:priyar ". */
  insert: string;
  /** What the row shows. */
  label: string;
  /** Right-hand hint: how many cached PRs match, or the key's meaning. */
  meta: string;
}

export interface Suggestions {
  /** The word being completed, as typed; "" when there is nothing to complete. */
  word: string;
  /** Heading above the rows: "author:" for values, "Keys" for key names. */
  heading: string;
  items: Suggestion[];
}

const KEYS: ReadonlyArray<[string, string]> = [
  ["repo:", "a repository"],
  ["org:", "an organisation"],
  ["label:", "a label"],
  ["author:", "who opened it"],
  ["reason:", "why it is in the inbox"],
  ["age:", "older or newer than, like >3d"],
  ["is:stale", "no activity for a while"],
];

const MAX = 6;

function count(map: Map<string, number>, k: string | null | undefined) {
  if (k) map.set(k, (map.get(k) ?? 0) + 1);
}

/** Suggestions for the last word of `text`. Empty when the text ends in a space. */
export function suggest(text: string, rows: readonly SuggestRow[], accounts: readonly string[] = []): Suggestions {
  const none: Suggestions = { word: "", heading: "", items: [] };
  const m = /(\S+)$/.exec(text);
  if (!m || text.endsWith('"')) return none;
  const word = m[1];
  const colon = word.indexOf(":");

  if (colon < 0) {
    const w = word.toLowerCase();
    const keys = accounts.length > 1 ? [...KEYS.slice(0, 2), ["account:", "the gh account that owns the org"] as [string, string], ...KEYS.slice(2)] : KEYS;
    const items = keys.filter(([k]) => k.startsWith(w) && k !== w).map(([k, hint]) => ({ insert: k, label: k, meta: hint }));
    return items.length ? { word, heading: "Keys", items: items.slice(0, MAX) } : none;
  }

  const key = word.slice(0, colon).toLowerCase();
  const part = word.slice(colon + 1).replace(/^@/, "").toLowerCase();
  const tally = new Map<string, number>();
  if (key === "author") for (const r of rows) count(tally, r.author_login);
  else if (key === "repo") for (const r of rows) count(tally, r.repo_full_name);
  else if (key === "org") for (const r of rows) count(tally, r.repo_full_name.split("/")[0]);
  else if (key === "label") for (const r of rows) for (const l of r.labels ?? []) count(tally, l);
  else if (key === "account" && accounts.length > 1) for (const a of accounts) tally.set(a, 0);
  else if (key === "reason") for (const c of REASON_CODES) tally.set(c.toLowerCase().replace(/_/g, "-"), 0);
  else return none;

  const items = [...tally]
    .filter(([v]) => v.toLowerCase().includes(part) && v.toLowerCase() !== part)
    // Prefix matches first, then by how many PRs, then alphabetical.
    .sort((a, b) => Number(b[0].toLowerCase().startsWith(part)) - Number(a[0].toLowerCase().startsWith(part)) || b[1] - a[1] || a[0].localeCompare(b[0]))
    .slice(0, MAX)
    .map(([v, n]) => ({ insert: `${key}:${/\s/.test(v) ? `"${v}"` : v} `, label: v, meta: n > 0 ? `${n} open` : "" }));
  return items.length ? { word, heading: `${key}:`, items } : none;
}

/** `text` with its last word replaced by `insert`. */
export function applySuggestion(text: string, insert: string): string {
  return text.replace(/\S+$/, insert);
}
