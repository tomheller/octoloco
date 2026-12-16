import { describe, expect, it } from "vitest";
import { applySuggestion, suggest } from "./suggest";

const rows = [
  { repo_full_name: "acme/api", author_login: "priyar" },
  { repo_full_name: "acme/web", author_login: "priyar" },
  { repo_full_name: "lumen/web", author_login: "carol" },
  { repo_full_name: "acme/api", author_login: "pr-labeler" },
];

describe("search suggestions", () => {
  it("a partial key offers the keys that start with it", () => {
    const s = suggest("au", rows);
    expect(s.heading).toBe("Keys");
    expect(s.items.map((i) => i.insert)).toEqual(["author:"]);
  });

  it("a finished key word offers nothing", () => {
    expect(suggest("is:stale", rows).items).toEqual([]);
    expect(suggest("", rows).items).toEqual([]);
    expect(suggest("repo:acme/api ", rows).items).toEqual([]);
  });

  it("author: lists logins from the cached PRs, most PRs first, with counts", () => {
    const s = suggest("author:", rows);
    expect(s.heading).toBe("author:");
    expect(s.items[0]).toEqual({ insert: "author:priyar ", label: "priyar", meta: "2 open" });
  });

  it("matches by prefix before substring, and an exact value is not suggested again", () => {
    expect(suggest("author:pr", rows).items.map((i) => i.label)).toEqual(["priyar", "pr-labeler"]);
    expect(suggest("author:carol", rows).items).toEqual([]);
  });

  it("org: and repo: come from the repo names", () => {
    expect(suggest("org:", rows).items.map((i) => i.label)).toEqual(["acme", "lumen"]);
    expect(suggest("repo:web", rows).items.map((i) => i.label)).toEqual(["acme/web", "lumen/web"]);
  });

  it("reason: offers the dash-cased reason names", () => {
    expect(suggest("reason:ci", rows).items.map((i) => i.insert)).toContain("reason:ci-failing ");
  });

  it("at most six rows; unknown keys offer nothing", () => {
    expect(suggest("reason:", rows).items.length).toBeLessThanOrEqual(6);
    expect(suggest("label:b", rows).items).toEqual([]);
  });

  it("picking replaces only the last word", () => {
    expect(applySuggestion("label:bug author:p", "author:priyar ")).toBe("label:bug author:priyar ");
  });
});

describe("label suggestions", () => {
  const rows = [
    { repo_full_name: "acme/api", labels: ["bug", "needs review"] },
    { repo_full_name: "acme/web", labels: ["bug"] },
  ];
  it("offers the labels of the cached PRs, most used first", () => {
    const s = suggest("label:", rows);
    expect(s.items.map((i) => i.label)).toEqual(["bug", "needs review"]);
    expect(s.items[0].meta).toBe("2 open");
  });
  it("quotes a label that has a space, and narrows as you type", () => {
    expect(suggest("label:nee", rows).items[0].insert).toBe('label:"needs review" ');
    expect(suggest("label:bu", rows).items[0].insert).toBe("label:bug ");
  });
});
