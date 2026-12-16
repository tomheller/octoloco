// Search query store (U14; #90): the search box text parsed into filter
// chips for repo, org, account, label, author, reason, age and stale, plus free text.
//
//   repo:acme/api  org:acme  label:"needs review"  author:tosca
//   reason:ci-failing  age:>3d  age:<12h  is:stale  stale:false  fix login
//
// Values may be quoted. A token with an unknown key is free text; a known
// key with an unusable value goes to `invalid` (shown, never applied). The
// filter state serializes to versioned JSON for saved filters, and
// toQueryText turns it back into text that parses to the same state.
// Pure apart from the store; nothing here throws.

import type { ReasonCode } from "../inbox/viewModel";

export const REASON_CODES: readonly ReasonCode[] = [
  "REVIEW_REQUESTED",
  "RE_REVIEW_REQUESTED",
  "NEW_COMMITS_SINCE_MY_REVIEW",
  "NEW_REPLIES_IN_MY_THREADS",
  "MENTIONED",
  "CHANGES_REQUESTED",
  "CI_FAILING",
  "MERGE_CONFLICT",
  "UNRESOLVED_THREADS",
  "READY_TO_MERGE",
  "AWAITING_REVIEWERS",
  "AWAITING_AUTHOR",
  "CI_PENDING",
  "BEHIND_BASE",
  "DRAFT",
];

export type AgeOp = ">" | ">=" | "<" | "<=";

/** PR age bound: `op` against `hours` (age:>3d is { op: ">", hours: 72 }). */
export interface AgeFilter {
  op: AgeOp;
  hours: number;
}

export interface QueryFilters {
  /** Free words, in order, joined by single spaces. */
  text: string;
  repo: string[];
  org: string[];
  /** The gh account that owns the PR's org. */
  account: string[];
  label: string[];
  author: string[];
  reason: ReasonCode[];
  age: AgeFilter | null;
  /** true: only stale PRs; false: hide stale ones; null: no filter. */
  stale: boolean | null;
  /** Tokens with a known key and an unusable value, as typed. */
  invalid: string[];
}

export type ChipKey = "repo" | "org" | "account" | "label" | "author" | "reason" | "age" | "stale";

export interface Chip {
  key: ChipKey;
  /** The token's value as toQueryText writes it. */
  value: string;
  /** Plain-text label for FilterChip. */
  label: string;
}

const MAX_QUERY = 2000;
const MAX_LABEL = 50;
const MAX_NAME = 100;
// A GitHub login, or an Enterprise Managed User login (handle_shortcode).
const LOGIN = /^(?=.{1,39}$)[A-Za-z0-9](?:[A-Za-z0-9-]*)(?:_[A-Za-z0-9]+)?$/;
const REPO_NAME = /^[A-Za-z0-9._-]{1,100}$/;
const AGE = /^(>=|<=|>|<)?(\d{1,5})(h|d|w)$/i;
const UNIT_HOURS = { h: 1, d: 24, w: 168 } as const;
const MAX_AGE_HOURS = 24 * 365 * 20;
const BARE_KEY = /^(repo|org|account|label|author|reason|age|stale):$/i;

export function emptyFilters(): QueryFilters {
  return { text: "", repo: [], org: [], account: [], label: [], author: [], reason: [], age: null, stale: null, invalid: [] };
}

export interface Token {
  /** Lower-cased key, or null for a plain word. */
  key: string | null;
  value: string;
  /** The token as typed. */
  raw: string;
}

/** Splits on whitespace, keeping "quoted values" (and key:"quoted values") whole. */
export function tokenize(input: unknown): Token[] {
  const s = typeof input === "string" ? input.slice(0, MAX_QUERY) : "";
  const out: Token[] = [];
  for (const m of s.matchAll(/(?:([A-Za-z]+):)?(?:"([^"]*)"?|(\S+))/g)) {
    const value = m[2] !== undefined ? m[2] : (m[3] ?? "");
    out.push({ key: m[1] !== undefined ? m[1].toLowerCase() : null, value, raw: m[0] });
  }
  return out;
}

/** repo:name or repo:owner/name, lower-cased; null when not a repo. */
export function parseRepo(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const parts = v.trim().split("/");
  const name = parts[parts.length - 1];
  if (parts.length > 2 || !REPO_NAME.test(name) || /^\.+$/.test(name)) return null;
  if (parts.length === 2 && !LOGIN.test(parts[0])) return null;
  return parts.join("/").toLowerCase();
}

/** A GitHub login (an optional leading @ is dropped), lower-cased. */
export function parseLogin(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const s = v.trim().replace(/^@/, "");
  return LOGIN.test(s) ? s.toLowerCase() : null;
}

/** A label as plain text, inner whitespace collapsed; case is kept. */
export function parseLabel(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const s = v.trim().replace(/\s+/g, " ");
  // No quotes (they would break the round trip) and no control characters.
  // eslint-disable-next-line no-control-regex
  if (s === "" || s.length > MAX_LABEL || /["\u0000-\u001f\u007f]/.test(s)) return null;
  return s;
}

/** reason:ci-failing, reason:CI_FAILING and reason:ci_failing all read CI_FAILING. */
export function parseReason(v: unknown): ReasonCode | null {
  if (typeof v !== "string") return null;
  const code = v.trim().toUpperCase().replace(/-/g, "_");
  return (REASON_CODES as readonly string[]).includes(code) ? (code as ReasonCode) : null;
}

/** age:>3d, age:<=12h, age:2w; a bare amount means older than (">"). */
export function parseAge(v: unknown): AgeFilter | null {
  if (typeof v !== "string") return null;
  const m = AGE.exec(v.trim());
  if (!m) return null;
  const hours = Number(m[2]) * UNIT_HOURS[m[3].toLowerCase() as keyof typeof UNIT_HOURS];
  if (!Number.isFinite(hours) || hours > MAX_AGE_HOURS) return null;
  return { op: (m[1] as AgeOp | undefined) ?? ">", hours };
}

function parseBool(v: string): boolean | null {
  const s = v.trim().toLowerCase();
  if (s === "true" || s === "yes") return true;
  if (s === "false" || s === "no") return false;
  return null;
}

function pushUnique<T extends string>(list: T[], v: T): void {
  if (!list.some((x) => x.toLowerCase() === v.toLowerCase())) list.push(v);
}

/** Parses search text into filters. Pure; never throws. */
export function parseQuery(input: unknown): QueryFilters {
  const f = emptyFilters();
  const words: string[] = [];
  try {
    for (const t of tokenize(input)) {
      const bad = () => f.invalid.push(t.raw);
      switch (t.key) {
        case "repo": {
          const r = parseRepo(t.value);
          if (r) pushUnique(f.repo, r);
          else bad();
          break;
        }
        case "org":
        case "account":
        case "author": {
          const l = parseLogin(t.value);
          if (l) pushUnique(f[t.key], l);
          else bad();
          break;
        }
        case "label": {
          const l = parseLabel(t.value);
          if (l) pushUnique(f.label, l);
          else bad();
          break;
        }
        case "reason": {
          const r = parseReason(t.value);
          if (r) pushUnique(f.reason, r);
          else bad();
          break;
        }
        case "age": {
          const a = parseAge(t.value);
          if (a) f.age = a; // the last age wins
          else bad();
          break;
        }
        case "stale": {
          const b = parseBool(t.value);
          if (b !== null) f.stale = b;
          else bad();
          break;
        }
        case "is":
          if (t.value.toLowerCase() === "stale") f.stale = true;
          else words.push(t.raw);
          break;
        default:
          // "label:" with nothing after it is an unfinished chip, not a word.
          if (BARE_KEY.test(t.raw)) bad();
          else words.push(t.raw);
      }
    }
  } catch {
    return emptyFilters();
  }
  f.text = words.join(" ");
  return f;
}

function ageText(a: AgeFilter): string {
  const [n, u] = a.hours % 168 === 0 && a.hours > 0 ? [a.hours / 168, "w"] : a.hours % 24 === 0 && a.hours > 0 ? [a.hours / 24, "d"] : [a.hours, "h"];
  return `${a.op}${n}${u}`;
}

function quote(v: string): string {
  return /\s/.test(v) ? `"${v}"` : v;
}

function reasonValue(r: ReasonCode): string {
  return r.toLowerCase().replace(/_/g, "-");
}

/** The chips a filter state shows, in a fixed order. */
export function chips(f: unknown): Chip[] {
  const ff = normalize(f) ?? emptyFilters();
  const out: Chip[] = [];
  for (const key of ["repo", "org", "account", "label", "author"] as const) {
    for (const v of ff[key]) out.push({ key, value: v, label: `${key}: ${v}` });
  }
  for (const r of ff.reason) out.push({ key: "reason", value: reasonValue(r), label: `reason: ${r.toLowerCase().replace(/_/g, " ")}` });
  if (ff.age) {
    const v = ageText(ff.age);
    out.push({ key: "age", value: v, label: `age ${v}` });
  }
  if (ff.stale !== null) out.push({ key: "stale", value: String(ff.stale), label: ff.stale ? "stale only" : "hide stale" });
  return out;
}

/** Text that parses back to the same filters (invalid tokens are dropped). */
export function toQueryText(f: unknown): string {
  const ff = normalize(f) ?? emptyFilters();
  const parts = chips(ff).map((c) => `${c.key}:${quote(c.value)}`);
  if (ff.text) parts.push(ff.text);
  return parts.join(" ");
}

function isObj(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null;
}

function normAge(a: unknown): AgeFilter | null {
  if (!isObj(a)) return null;
  const ops: readonly unknown[] = [">", ">=", "<", "<="];
  const h = a.hours;
  if (!ops.includes(a.op) || typeof h !== "number" || !Number.isInteger(h) || h < 0 || h > MAX_AGE_HOURS) return null;
  return { op: a.op as AgeOp, hours: h };
}

/** Validates any value into a filter state (invalid tokens dropped); null when it is not an object. */
export function normalize(v: unknown): QueryFilters | null {
  if (!isObj(v)) return null;
  const list = <T extends string>(x: unknown, parse: (s: unknown) => T | null): T[] => {
    const out: T[] = [];
    for (const s of Array.isArray(x) ? x : []) {
      const p = parse(s);
      if (p) pushUnique(out, p);
    }
    return out;
  };
  return {
    // Free text is re-parsed so chip syntax cannot hide inside it.
    text: typeof v.text === "string" ? parseQuery(v.text).text : "",
    repo: list(v.repo, parseRepo),
    org: list(v.org, parseLogin),
    account: list(v.account, parseLogin),
    label: list(v.label, parseLabel),
    author: list(v.author, parseLogin),
    reason: list(v.reason, parseReason),
    age: normAge(v.age),
    stale: typeof v.stale === "boolean" ? v.stale : null,
    invalid: [],
  };
}

export const SAVED_FILTER_VERSION = 1;

export interface SavedFilter {
  name: string;
  filters: QueryFilters;
}

/** A saved filter as JSON text: { v, name, filters } (invalid tokens are not saved). */
export function serializeFilters(f: unknown, name: unknown = ""): string {
  const { invalid: _invalid, ...filters } = normalize(f) ?? emptyFilters();
  return JSON.stringify({ v: SAVED_FILTER_VERSION, name: typeof name === "string" ? name.slice(0, MAX_NAME) : "", filters });
}

/** Reads a saved filter back; null for anything that is not one. */
export function deserializeFilters(json: unknown): SavedFilter | null {
  if (typeof json !== "string") return null;
  let o: unknown;
  try {
    o = JSON.parse(json);
  } catch {
    return null;
  }
  if (!isObj(o) || o.v !== SAVED_FILTER_VERSION) return null;
  const filters = normalize(o.filters);
  if (!filters) return null;
  return { name: typeof o.name === "string" ? o.name.slice(0, MAX_NAME) : "", filters };
}

export interface QueryState {
  /** The search box text. */
  text: string;
  filters: QueryFilters;
}

export interface QueryStore {
  /** Svelte store contract: called now and after every change. */
  subscribe(run: (s: QueryState) => void): () => void;
  get(): QueryState;
  /** Sets the search box text and re-parses it. */
  setText(text: unknown): void;
  /** Adds one chip as if typed; an unusable value changes nothing and returns false. */
  addChip(key: ChipKey, value: unknown): boolean;
  removeChip(key: ChipKey, value?: unknown): void;
  clear(): void;
  /** Saved-filter JSON for the current state. */
  toJSON(name?: string): string;
  /** Applies a saved filter; false (no change) when it is not one. */
  loadJSON(json: unknown): boolean;
}

export function createQueryStore(initialText: unknown = ""): QueryStore {
  let state: QueryState = { text: "", filters: emptyFilters() };
  const subs = new Set<(s: QueryState) => void>();
  const emit = () => {
    for (const run of [...subs]) {
      try {
        run(state);
      } catch {
        // a broken subscriber never stops the others
      }
    }
  };
  const setFilters = (filters: QueryFilters) => {
    const invalid = filters.invalid;
    const clean = normalize(filters) ?? emptyFilters();
    const text = [toQueryText(clean), ...invalid].filter(Boolean).join(" ");
    state = { text, filters: { ...clean, invalid: [...invalid] } };
    emit();
  };
  const setText = (text: unknown) => {
    const t = typeof text === "string" ? text.slice(0, MAX_QUERY) : "";
    state = { text: t, filters: parseQuery(t) };
    emit();
  };
  setText(initialText);

  return {
    subscribe(run) {
      subs.add(run);
      try {
        run(state);
      } catch {
        // ignore
      }
      return () => {
        subs.delete(run);
      };
    },
    get: () => state,
    setText,
    addChip(key, value) {
      const one = parseQuery(`${key}:${quote(String(value ?? "").trim())}`);
      if (one.invalid.length || chips(one).length === 0) return false;
      const f = state.filters;
      setFilters({
        ...f,
        repo: [...f.repo, ...one.repo],
        org: [...f.org, ...one.org],
        account: [...f.account, ...one.account],
        label: [...f.label, ...one.label],
        author: [...f.author, ...one.author],
        reason: [...f.reason, ...one.reason],
        age: one.age ?? f.age,
        stale: one.stale ?? f.stale,
      });
      return true;
    },
    removeChip(key, value) {
      const f = state.filters;
      const drop = <T extends string>(xs: T[], parse: (s: unknown) => string | null): T[] => {
        const target = parse(value);
        return target === null ? xs : xs.filter((x) => x.toLowerCase() !== target.toLowerCase());
      };
      setFilters({
        ...f,
        repo: key === "repo" ? drop(f.repo, parseRepo) : f.repo,
        org: key === "org" ? drop(f.org, parseLogin) : f.org,
        account: key === "account" ? drop(f.account, parseLogin) : f.account,
        label: key === "label" ? drop(f.label, parseLabel) : f.label,
        author: key === "author" ? drop(f.author, parseLogin) : f.author,
        reason: key === "reason" ? drop(f.reason, parseReason) : f.reason,
        age: key === "age" ? null : f.age,
        stale: key === "stale" ? null : f.stale,
      });
    },
    clear: () => setText(""),
    toJSON: (name = "") => serializeFilters(state.filters, name),
    loadJSON(json) {
      const saved = deserializeFilters(json);
      if (!saved) return false;
      setFilters(saved.filters);
      return true;
    },
  };
}

/** The row fields a search can match. */
export interface SearchRow {
  repo_full_name: string;
  number: number;
  title: string;
  author_login: string | null;
  reason: string;
  is_stale: boolean;
  remote_updated_at: string;
  labels?: string[];
}

/**
 * True when a row passes the filters. Values of one key are alternatives
 * (OR); different keys all have to hold (AND). `accountOf` names the gh
 * account that owns an org (null when unknown, which never matches).
 */
export function matchesFilters(row: SearchRow, f: QueryFilters, accountOf: (org: string) => string | null, nowMs: number): boolean {
  const lc = (x: string) => x.toLowerCase();
  const any = (wanted: string[], have: string | null | undefined) => wanted.length === 0 || (have != null && wanted.some((w) => lc(w) === lc(have)));
  const org = row.repo_full_name.split("/")[0] ?? "";
  if (!any(f.repo, row.repo_full_name)) return false;
  if (!any(f.org, org)) return false;
  if (!any(f.account, accountOf(org))) return false;
  if (!any(f.author, row.author_login)) return false;
  if (f.label.length && !f.label.some((l) => (row.labels ?? []).some((x) => lc(x) === lc(l)))) return false;
  if (f.reason.length && !f.reason.includes(row.reason as ReasonCode)) return false;
  if (f.stale !== null && row.is_stale !== f.stale) return false;
  if (f.age) {
    const t = Date.parse(row.remote_updated_at);
    if (!Number.isFinite(t)) return false;
    const hours = (nowMs - t) / 3_600_000;
    const { op, hours: h } = f.age;
    const ok = op === ">" ? hours > h : op === ">=" ? hours >= h : op === "<" ? hours < h : hours <= h;
    if (!ok) return false;
  }
  if (f.text) {
    const hay = lc(`${row.title} ${row.repo_full_name}#${row.number} ${row.author_login ?? ""}`);
    if (!f.text.split(" ").every((w) => hay.includes(lc(w)))) return false;
  }
  return true;
}
