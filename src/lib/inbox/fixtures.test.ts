// U1 (#71): web tests build inbox rows only through the shared fixture helper.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";
import { ENRICHED_ROW_FIELDS, inboxRow } from "./fixtures";

const SRC = "src";
const HELPER = join(SRC, "lib/inbox/fixtures.ts");

function webTestFiles(dir: string): string[] {
  const out: string[] = [];
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) out.push(...webTestFiles(path));
    else if (/\.test\.ts$/.test(name)) out.push(path);
  }
  return out;
}

// --- U1 clause 1 (#71): one helper, base held in a variable, carries the enriched fields ---
describe("U1 clause 1 (#71): inbox row fixture helper", () => {
  it("clause 1: every helper row carries repo_full_name, ci_state, review_decision, additions, deletions", () => {
    const r = inboxRow() as Record<string, unknown>;
    for (const field of ENRICHED_ROW_FIELDS) expect(r).toHaveProperty(field);
    expect(r.repo_full_name).toBe("acme/app");
  });

  it("clause 1: overrides replace fields and keep the rest", () => {
    const r = inboxRow({ number: 7, reason: "CI_FAILING" }) as Record<string, unknown>;
    expect(r.number).toBe(7);
    expect(r.reason).toBe("CI_FAILING");
    for (const field of ENRICHED_ROW_FIELDS) expect(r).toHaveProperty(field);
  });

  it("clause 1: the base row is a variable, not a fresh literal in the return", () => {
    const src = readFileSync(HELPER, "utf8");
    expect(src).toMatch(/const BASE_ROW = \{/);
    for (const field of ENRICHED_ROW_FIELDS) expect(src).toMatch(new RegExp(`\\n  ${field}:`));
  });

  it("clause 1: no web test builds an InboxRow literal directly", () => {
    const offenders = webTestFiles(SRC)
      .filter((f) => /\bremote_updated_at\s*:/.test(readFileSync(f, "utf8")))
      .map((f) => relative(SRC, f));
    expect(offenders).toEqual([]);
  });

  it("clause 1: every web test that types an inbox row imports the helper", () => {
    const users = webTestFiles(SRC).filter((f) =>
      /\bInboxRow(_Serialize|_Deserialize)?\b/.test(readFileSync(f, "utf8")),
    );
    expect(users.length).toBeGreaterThan(0);
    for (const f of users) expect(readFileSync(f, "utf8")).toMatch(/from "[./]*(inbox\/)?fixtures"/);
  });
});

// --- U11 (#97): fixture rows carry head_sha and last_viewed_sha ---
describe("U11 (#97): fixture rows carry head_sha and last_viewed_sha", () => {
  it("inboxRow() returns both keys, null by default", () => {
    const r = inboxRow() as Record<string, unknown>;
    expect(r).toHaveProperty("head_sha", null);
    expect(r).toHaveProperty("last_viewed_sha", null);
  });

  it("an override replaces both", () => {
    // A variable, not a fresh literal: no excess-property check before the bindings declare them.
    const over = { number: 3, head_sha: "abc123", last_viewed_sha: "def456" };
    const r = inboxRow(over) as Record<string, unknown>;
    expect(r.head_sha).toBe("abc123");
    expect(r.last_viewed_sha).toBe("def456");
  });
});
