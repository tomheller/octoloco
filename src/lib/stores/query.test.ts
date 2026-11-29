// U14 (#90): search chips for repo, org, label, author, reason, age and
// stale, parsed from the search text; filters serialize for saved filters.
import { describe, expect, it } from "vitest";
import {
  REASON_CODES,
  applySavedFilter,
  chips,
  createQueryStore,
  deserializeFilters,
  emptyFilters,
  parseAge,
  parseQuery,
  serializeFilters,
  toQueryText,
  tokenize,
  type QueryFilters,
  type QueryState,
} from "./query";

const f = (over: Partial<QueryFilters> = {}): QueryFilters => ({ ...emptyFilters(), ...over });

// --- #90 clause 1: filter tokens for repo, org, label, author, reason and age ---
describe("U14 clause 1 (#90): query.ts parses filter tokens", () => {
  it.each([
    ["repo with owner", "repo:Acme/API", f({ repo: ["acme/api"] })],
    ["repo name only", "repo:octoloco", f({ repo: ["octoloco"] })],
    ["org", "org:acme", f({ org: ["acme"] })],
    ["org with @", "org:@Acme", f({ org: ["acme"] })],
    ["label", "label:bug", f({ label: ["bug"] })],
    ["quoted label with spaces", 'label:"needs review"', f({ label: ["needs review"] })],
    ["author", "author:TomH", f({ author: ["tomh"] })],
    ["reason kebab", "reason:ci-failing", f({ reason: ["CI_FAILING"] })],
    ["reason code", "reason:REVIEW_REQUESTED", f({ reason: ["REVIEW_REQUESTED"] })],
    ["reason snake lower", "reason:merge_conflict", f({ reason: ["MERGE_CONFLICT"] })],
    ["age older than days", "age:>3d", f({ age: { op: ">", hours: 72 } })],
    ["age younger than hours", "age:<12h", f({ age: { op: "<", hours: 12 } })],
    ["age at most weeks", "age:<=2w", f({ age: { op: "<=", hours: 336 } })],
    ["bare age means older than", "age:5d", f({ age: { op: ">", hours: 120 } })],
    ["is:stale", "is:stale", f({ stale: true })],
    ["stale:false", "stale:false", f({ stale: false })],
    ["key case is ignored", "REPO:acme/api Org:acme", f({ repo: ["acme/api"], org: ["acme"] })],
    ["free text only", "fix login", f({ text: "fix login" })],
    ["empty", "", f()],
    ["only spaces", "   ", f()],
  ] as const)("%s", (_n, q, want) => {
    expect(parseQuery(q)).toEqual(want);
  });

  it("a mixed query splits into chips and free text, keeping word order", () => {
    expect(parseQuery('fix repo:acme/api  org:acme label:"needs review" author:tomh reason:ci-failing age:>3d login is:stale')).toEqual({
      text: "fix login",
      repo: ["acme/api"],
      org: ["acme"],
      label: ["needs review"],
      author: ["tomh"],
      reason: ["CI_FAILING"],
      age: { op: ">", hours: 72 },
      stale: true,
      invalid: [],
    });
  });

  it("repeated keys collect values, deduplicated ignoring case; the last age wins", () => {
    expect(parseQuery("org:acme org:beta org:ACME label:Bug label:bug age:>1d age:<2w")).toEqual(
      f({ org: ["acme", "beta"], label: ["Bug"], age: { op: "<", hours: 336 } }),
    );
  });

  it("every reason code is accepted in kebab case", () => {
    for (const r of REASON_CODES) expect(parseQuery(`reason:${r.toLowerCase().replace(/_/g, "-")}`).reason).toEqual([r]);
  });

  it.each([
    ["repo:a/b/c"],
    ["repo:-bad/x"],
    ["repo:.."],
    ["org:bad_login!"],
    ["author:"],
    ["label:"],
    ['label:""'],
    ["reason:sleepy"],
    ["age:3"],
    ["age:>3y"],
    ["age:>-3d"],
    ["age:999999d"],
    ["stale:maybe"],
  ])("an unusable value is invalid, never applied: %s", (q) => {
    const p = parseQuery(q);
    expect(p.invalid).toEqual([q]);
    expect(chips(p)).toEqual([]);
    expect(p.text).toBe("");
  });

  it("unknown keys, urls and is:other stay free text", () => {
    expect(parseQuery("foo:bar https://github.com is:open")).toEqual(f({ text: "foo:bar https://github.com is:open" }));
  });

  it("tokenize keeps quoted values whole, including an unclosed quote", () => {
    expect(tokenize('label:"a b" "free phrase" x')).toEqual([
      { key: "label", value: "a b", raw: 'label:"a b"' },
      { key: null, value: "free phrase", raw: '"free phrase"' },
      { key: null, value: "x", raw: "x" },
    ]);
    expect(parseQuery('label:"half open').label).toEqual(["half open"]);
  });

  it("hostile input never throws", () => {
    for (const q of [null, undefined, 42, {}, [], "repo:".repeat(5000), '"'.repeat(999), "label:\u0000x"]) {
      expect(() => parseQuery(q)).not.toThrow();
    }
    expect(parseQuery(null)).toEqual(f());
    expect(parseQuery("label:\u0000x").label).toEqual([]);
  });

  it("parseAge reads units h, d and w", () => {
    expect(parseAge(">=36h")).toEqual({ op: ">=", hours: 36 });
    expect(parseAge("1W")).toEqual({ op: ">", hours: 168 });
    expect(parseAge("soon")).toBeNull();
  });

  it("chips give one labelled chip per filter, in a fixed order", () => {
    expect(chips(parseQuery("is:stale age:>3d reason:ci-failing author:tomh label:bug org:acme repo:acme/api"))).toEqual([
      { key: "repo", value: "acme/api", label: "repo: acme/api" },
      { key: "org", value: "acme", label: "org: acme" },
      { key: "label", value: "bug", label: "label: bug" },
      { key: "author", value: "tomh", label: "author: tomh" },
      { key: "reason", value: "ci-failing", label: "reason: ci failing" },
      { key: "age", value: ">3d", label: "age >3d" },
      { key: "stale", value: "true", label: "stale only" },
    ]);
  });

  it("toQueryText writes text that parses back to the same filters", () => {
    for (const q of [
      'fix repo:acme/api org:acme label:"needs review" author:tomh reason:ci-failing age:>3d is:stale login',
      "age:<=36h stale:false",
      "age:<2w reason:draft reason:mentioned",
      "",
    ]) {
      const p = parseQuery(q);
      expect(parseQuery(toQueryText(p))).toEqual(p);
    }
  });
});

// --- #90 clause 2: filter state serializes to JSON for saved filters ---
describe("U14 clause 2 (#90): filter state serializes to JSON for saved filters", () => {
  const q = 'fix repo:acme/api org:acme label:"needs review" author:tomh reason:ci-failing age:>3d is:stale';

  it("serializes to versioned JSON with a name and every filter", () => {
    const json = serializeFilters(parseQuery(q), "My CI fires");
    expect(JSON.parse(json)).toEqual({
      v: 1,
      name: "My CI fires",
      filters: {
        text: "fix",
        repo: ["acme/api"],
        org: ["acme"],
        label: ["needs review"],
        author: ["tomh"],
        reason: ["CI_FAILING"],
        age: { op: ">", hours: 72 },
        stale: true,
      },
    });
  });

  it("round-trips: deserialize(serialize(f)) gives f back", () => {
    for (const text of [q, "", "age:<12h stale:false", "label:bug label:Docs", "reason:draft x y"]) {
      const p = parseQuery(text);
      expect(deserializeFilters(serializeFilters(p, "n"))).toEqual({ name: "n", filters: p });
    }
  });

  it("invalid tokens are not saved", () => {
    const json = serializeFilters(parseQuery("reason:sleepy org:acme"));
    expect(JSON.parse(json).filters).not.toHaveProperty("invalid");
    expect(deserializeFilters(json)?.filters).toEqual(f({ org: ["acme"] }));
  });

  it("rejects what is not a saved filter", () => {
    for (const bad of [null, 3, "", "not json", "[]", '{"v":2,"filters":{}}', '{"v":1}', '{"v":1,"filters":"x"}']) {
      expect(deserializeFilters(bad)).toBeNull();
    }
  });

  it("cleans hostile saved values field by field", () => {
    const json = JSON.stringify({
      v: 1,
      name: 7,
      filters: {
        text: "hi repo:acme/x",
        repo: ["acme/api", "a/b/c", 5],
        org: ["<script>"],
        label: ['say "hi"', "ok"],
        author: ["tomh", "TOMH"],
        reason: ["CI_FAILING", "NOPE"],
        age: { op: "!", hours: 3 },
        stale: "yes",
        extra: "dropped",
      },
    });
    expect(deserializeFilters(json)).toEqual({
      name: "",
      filters: f({ text: "hi", repo: ["acme/api"], label: ["ok"], author: ["tomh"], reason: ["CI_FAILING"] }),
    });
  });
});

// --- #90 clause 3: the store over tokenized queries ---
describe("U14 clause 3 (#90): query store over tokenized queries", () => {
  it("setText parses and notifies subscribers; unsubscribe stops them", () => {
    const s = createQueryStore();
    const seen: QueryState[] = [];
    const off = s.subscribe((v) => seen.push(v));
    s.setText("org:acme fix");
    off();
    s.setText("org:beta");
    expect(seen.map((v) => [v.text, v.filters.org, v.filters.text])).toEqual([
      ["", [], ""],
      ["org:acme fix", ["acme"], "fix"],
    ]);
    expect(s.get().filters.org).toEqual(["beta"]);
  });

  it("addChip adds a chip as if typed and rewrites the text; a bad value changes nothing", () => {
    const s = createQueryStore("fix");
    expect(s.addChip("label", "needs review")).toBe(true);
    expect(s.addChip("age", ">3d")).toBe(true);
    expect(s.addChip("reason", "ci-failing")).toBe(true);
    expect(s.get().text).toBe('label:"needs review" reason:ci-failing age:>3d fix');
    expect(parseQuery(s.get().text)).toEqual(s.get().filters);
    const before = s.get();
    expect(s.addChip("org", "bad login!")).toBe(false);
    expect(s.addChip("reason", "sleepy")).toBe(false);
    expect(s.get()).toBe(before);
  });

  it("removeChip removes one chip and keeps the rest", () => {
    const s = createQueryStore("org:acme org:beta age:>3d is:stale reason:draft fix");
    s.removeChip("org", "ACME");
    s.removeChip("age");
    s.removeChip("reason", "draft");
    expect(s.get().filters).toEqual(f({ org: ["beta"], stale: true, text: "fix" }));
    expect(s.get().text).toBe("org:beta stale:true fix");
  });

  it("saved filters load into the store; junk does not", () => {
    const a = createQueryStore('repo:acme/api label:"needs review" age:<1w');
    const json = a.toJSON("mine");
    const b = createQueryStore("something else");
    expect(b.loadJSON(json)).toBe(true);
    expect(b.get().filters).toEqual(a.get().filters);
    expect(b.loadJSON("{nope")).toBe(false);
    expect(b.get().filters).toEqual(a.get().filters);
  });

  it("clear empties the query", () => {
    const s = createQueryStore("org:acme");
    s.clear();
    expect(s.get()).toEqual({ text: "", filters: f() });
  });

  it("a throwing subscriber does not stop the others", () => {
    const s = createQueryStore();
    const seen: string[] = [];
    s.subscribe(() => {
      throw new Error("boom");
    });
    s.subscribe((v) => seen.push(v.text));
    s.setText("x");
    expect(seen).toEqual(["", "x"]);
  });
});

describe("U27 clause 2 (#183): applySavedFilter re-applies a saved query", () => {
  it("re-applies a saved filter's query to the store", () => {
    const saved = createQueryStore('repo:acme/api label:"needs review" is:stale fix').toJSON("mine");
    const s = createQueryStore("org:other");
    expect(applySavedFilter(s, saved)).toBe(true);
    expect(s.get().filters).toEqual(f({ repo: ["acme/api"], label: ["needs review"], stale: true, text: "fix" }));
    expect(s.get().text).toBe('repo:acme/api label:"needs review" stale:true fix');
  });

  it("leaves the store alone for a query that is not a saved filter", () => {
    const s = createQueryStore("org:acme");
    const before = s.get();
    expect(applySavedFilter(s, "{nope")).toBe(false);
    expect(applySavedFilter(s, JSON.stringify({ v: 99, filters: {} }))).toBe(false);
    expect(applySavedFilter(s, null)).toBe(false);
    expect(s.get()).toBe(before);
  });
});
