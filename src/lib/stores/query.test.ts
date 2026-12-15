// U14 (#90): search chips for repo, org, label, author, reason, age and
// stale, parsed from the search text; filters serialize for saved filters.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { inboxRow } from "../inbox/fixtures";
import Sidebar from "../shell/Sidebar.svelte";
import { mockApi } from "../shell/mockApi";
import {
  REASON_CODES,
  chips,
  createQueryStore,
  deserializeFilters,
  matchesFilters,
  emptyFilters,
  parseAge,
  parseQuery,
  serializeFilters,
  toQueryText,
  tokenize,
  type QueryFilters,
  type SearchRow,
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
    ["author", "author:Tosca", f({ author: ["tosca"] })],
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
    expect(parseQuery('fix repo:acme/api  org:acme label:"needs review" author:tosca reason:ci-failing age:>3d login is:stale')).toEqual({
      text: "fix login",
      repo: ["acme/api"],
      org: ["acme"],
      account: [],
      label: ["needs review"],
      author: ["tosca"],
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
    expect(chips(parseQuery("is:stale age:>3d reason:ci-failing author:tosca label:bug org:acme repo:acme/api"))).toEqual([
      { key: "repo", value: "acme/api", label: "repo: acme/api" },
      { key: "org", value: "acme", label: "org: acme" },
      { key: "label", value: "bug", label: "label: bug" },
      { key: "author", value: "tosca", label: "author: tosca" },
      { key: "reason", value: "ci-failing", label: "reason: ci failing" },
      { key: "age", value: ">3d", label: "age >3d" },
      { key: "stale", value: "true", label: "stale only" },
    ]);
  });

  it("toQueryText writes text that parses back to the same filters", () => {
    for (const q of [
      'fix repo:acme/api org:acme label:"needs review" author:tosca reason:ci-failing age:>3d is:stale login',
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
  const q = 'fix repo:acme/api org:acme label:"needs review" author:tosca reason:ci-failing age:>3d is:stale';

  it("serializes to versioned JSON with a name and every filter", () => {
    const json = serializeFilters(parseQuery(q), "My CI fires");
    expect(JSON.parse(json)).toEqual({
      v: 1,
      name: "My CI fires",
      filters: {
        text: "fix",
        repo: ["acme/api"],
        org: ["acme"],
        account: [],
        label: ["needs review"],
        author: ["tosca"],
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
        author: ["tosca", "TOSCA"],
        reason: ["CI_FAILING", "NOPE"],
        age: { op: "!", hours: 3 },
        stale: "yes",
        extra: "dropped",
      },
    });
    expect(deserializeFilters(json)).toEqual({
      name: "",
      filters: f({ text: "hi", repo: ["acme/api"], label: ["ok"], author: ["tosca"], reason: ["CI_FAILING"] }),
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

// --- #193: saved filters apply on click, save and delete from the sidebar (U27) ---
describe("U27 (#193): saved filters from the sidebar", () => {
  const gh = { label: "gh · alice · authenticated", tone: "ok" as const };
  const MINE = '{"v":1,"name":"mine","filters":{"repo":["acme/api"]}}';
  const CI = '{"v":1,"name":"ci","filters":{"reason":["CI_FAILING"]}}';
  const seeded = () => {
    const api = mockApi();
    api.savedFilters = [
      { id: 1, name: "mine", query_json: MINE },
      { id: 2, name: "ci", query_json: CI },
    ];
    return api;
  };

  it("U27 clause 1 (#193): clicking a saved filter calls applySavedFilter with its query", async () => {
    const api = seeded();
    const applySavedFilter = vi.fn();
    render(Sidebar, { gh, savedApi: api, applySavedFilter });
    await fireEvent.click(await screen.findByRole("button", { name: "ci" }));
    expect(applySavedFilter).toHaveBeenCalledTimes(1);
    expect(applySavedFilter).toHaveBeenCalledWith(CI);
  });

  it("U27 clause 1 (#193): by default the click re-applies the chips to the query store", async () => {
    const api = seeded();
    const query = createQueryStore("org:other");
    render(Sidebar, { gh, savedApi: api, query });
    await fireEvent.click(await screen.findByRole("button", { name: "mine" }));
    expect(chips(query.get().filters).map((c) => c.label)).toEqual(["repo: acme/api"]);
  });

  it("U27 clause 2 (#193): saving calls save_saved_filter with the name and active chips", async () => {
    const api = mockApi();
    const query = createQueryStore('repo:acme/api label:"needs review"');
    render(Sidebar, { gh, savedApi: api, query });
    await fireEvent.click(await screen.findByRole("button", { name: /Save current filter/ }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Filter name" }), { target: { value: "  Review api  " } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.calls.saveSavedFilter).toHaveLength(1));
    const [name, json] = api.calls.saveSavedFilter[0];
    expect(name).toBe("Review api");
    expect(json).toBe(query.toJSON("Review api"));
    const saved = deserializeFilters(json)!;
    expect(chips(saved.filters)).toEqual(chips(query.get().filters));
    // The new row is listed from the reloaded table.
    expect(await screen.findByRole("button", { name: "Review api" })).toBeTruthy();
  });

  it("U27 clause 2 (#193): saving is unavailable without active chips", async () => {
    const api = mockApi();
    render(Sidebar, { gh, savedApi: api, query: createQueryStore() });
    const btn = (await screen.findByRole("button", { name: /Save current filter/ })) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
    expect(api.calls.saveSavedFilter).toEqual([]);
  });

  it("U27 clause 3 (#193): deleting calls remove_saved_filter and drops the row", async () => {
    const api = seeded();
    render(Sidebar, { gh, savedApi: api });
    await fireEvent.click(await screen.findByRole("button", { name: "Delete saved filter mine" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "mine" })).toBeNull());
    expect(api.calls.removeSavedFilter).toEqual([1]);
    expect(api.savedFilters.map((r) => r.name)).toEqual(["ci"]);
    expect(screen.getByRole("button", { name: "ci" })).toBeTruthy();
  });

  it("U27 clause 3 (#193): a failed delete keeps the row and says so", async () => {
    const api = seeded();
    api.removeSavedFilterImpl = async () => ({ error: "Database" });
    render(Sidebar, { gh, savedApi: api });
    await fireEvent.click(await screen.findByRole("button", { name: "Delete saved filter mine" }));
    expect((await screen.findByRole("alert")).textContent).toBe("The filter could not be deleted.");
    expect(screen.getByRole("button", { name: "mine" })).toBeTruthy();
  });
});

describe("account: key and row matching", () => {
  const row = (o: Partial<SearchRow> = {}): SearchRow =>
    inboxRow({ repo_full_name: "corp/api", number: 7, title: "Fix login", author_login: "bob", reason: "REVIEW_REQUESTED", is_stale: false, ["remote_updated_at"]: "2026-01-01T00:00:00Z", labels: ["bug"], ...o });
  const owner = (org: string) => (org === "corp" ? "tom-work" : org === "acme" ? "tom" : null);
  const now = Date.parse("2026-01-02T00:00:00Z");

  it("parses account: as a chip and writes it back", () => {
    const f = parseQuery("account:Tom-Work fix");
    expect(f.account).toEqual(["tom-work"]);
    expect(chips(f)[0]).toMatchObject({ key: "account", label: "account: tom-work" });
    expect(toQueryText(f)).toBe("account:tom-work fix");
    expect(parseQuery("account:").invalid).toEqual(["account:"]);
  });

  it("Enterprise Managed User logins with an underscore are valid account and author values", () => {
    expect(parseQuery("account:jane-doe_acme author:jane_acme").account).toEqual(["jane-doe_acme"]);
    expect(parseQuery("author:jane_acme").author).toEqual(["jane_acme"]);
    expect(parseQuery("account:a_b_c").invalid).toEqual(["account:a_b_c"]);
  });

  it("account matches the org's owning account, any case; unknown owners never match", () => {
    expect(matchesFilters(row(), parseQuery("account:TOM-WORK"), owner, now)).toBe(true);
    expect(matchesFilters(row(), parseQuery("account:tom"), owner, now)).toBe(false);
    expect(matchesFilters(row({ repo_full_name: "mystery/x" }), parseQuery("account:tom"), owner, now)).toBe(false);
  });

  it("keys are ANDed and values of one key are ORed", () => {
    expect(matchesFilters(row(), parseQuery("org:acme org:corp author:bob"), owner, now)).toBe(true);
    expect(matchesFilters(row(), parseQuery("org:corp author:alice"), owner, now)).toBe(false);
    expect(matchesFilters(row(), parseQuery("label:Bug reason:review-requested"), owner, now)).toBe(true);
    expect(matchesFilters(row(), parseQuery("reason:ci-failing"), owner, now)).toBe(false);
  });

  it("text, age and stale narrow rows too", () => {
    expect(matchesFilters(row(), parseQuery("login"), owner, now)).toBe(true);
    expect(matchesFilters(row(), parseQuery("nothing"), owner, now)).toBe(false);
    expect(matchesFilters(row(), parseQuery("age:<2d"), owner, now)).toBe(true);
    expect(matchesFilters(row(), parseQuery("age:>2d"), owner, now)).toBe(false);
    expect(matchesFilters(row({ is_stale: true }), parseQuery("is:stale"), owner, now)).toBe(true);
    expect(matchesFilters(row(), parseQuery("is:stale"), owner, now)).toBe(false);
  });
});
