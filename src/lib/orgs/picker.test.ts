// U7 / S5 (#42): org picker view model, pure.
import { describe, expect, it } from "vitest";
import { anyOrgEnabled, firstRunSteps, orgListView, orgsErrorMessage, withEnabled } from "./picker";

// --- U7 clause 1 (#42): the list shown comes from list_orgs as stored ---
describe("U7 clause 1 (#42): orgListView", () => {
  it("keeps the stored enabled flag and sorts by name", () => {
    const v = orgListView([
      { login: "zeta", enabled: false },
      { login: "Acme", enabled: true },
      { login: "beta", enabled: false },
    ]);
    expect(v.rows.map((r) => [r.login, r.enabled])).toEqual([
      ["Acme", true],
      ["beta", false],
      ["zeta", false],
    ]);
    expect(v.enabledCount).toBe(1);
  });

  const hostile: Array<[string, unknown, Array<[string, string, boolean, boolean]>, number]> = [
    ["null", null, [], 0],
    ["not an array", { login: "a" }, [], 0],
    ["junk entries", [null, 7, "acme", { enabled: true }], [["", "(unnamed org)", true, false]], 0],
    [
      "duplicates differing only by case keep the first",
      [
        { login: "Acme", enabled: false },
        { login: "acme", enabled: true },
        { login: "ACME", enabled: true },
      ],
      [["Acme", "Acme", false, true]],
      2,
    ],
    ["empty and blank logins", [{ login: "", enabled: true }, { login: "   ", enabled: false }], [
      ["", "(unnamed org)", true, false],
      ["", "(unnamed org)", false, false],
    ], 0],
    ["markup stays plain text", [{ login: "<img src=x onerror=alert(1)>", enabled: false }], [
      ["<img src=x onerror=alert(1)>", "<img src=x onerror=alert(1)>", false, true],
    ], 0],
    ["control characters are stripped from the label only", [{ login: "ev\u0000il\nco", enabled: true }], [
      ["ev\u0000il\nco", "evilco", true, true],
    ], 0],
    ["enabled must be exactly true", [{ login: "a", enabled: "true" }, { login: "b", enabled: 1 }], [
      ["a", "a", false, true],
      ["b", "b", false, true],
    ], 0],
  ];
  it.each(hostile)("%s", (_n, input, rows, dupes) => {
    const v = orgListView(input);
    expect(v.rows.map((r) => [r.login, r.label, r.enabled, r.toggleable])).toEqual(rows);
    expect(v.duplicates).toBe(dupes);
  });

  it("very long names are shortened for display but sent back whole", () => {
    const long = "a".repeat(300);
    const [r] = orgListView([{ login: long, enabled: false }]).rows;
    expect(r.login).toBe(long);
    expect(r.label).toBe(`${"a".repeat(100)}…`);
  });

  it("handles 500 orgs", () => {
    const many = Array.from({ length: 500 }, (_, i) => ({ login: `org-${String(i).padStart(3, "0")}`, enabled: i % 7 === 0 }));
    const v = orgListView(many);
    expect(v.rows).toHaveLength(500);
    expect(v.enabledCount).toBe(72);
    expect(v.rows[0].login).toBe("org-000");
    expect(v.rows[499].login).toBe("org-499");
  });

  it("withEnabled changes exactly one login and copies the list", () => {
    const list = [
      { login: "a", enabled: false },
      { login: "b", enabled: false },
    ];
    const next = withEnabled(list, "b", true);
    expect(next).toEqual([
      { login: "a", enabled: false },
      { login: "b", enabled: true },
    ]);
    expect(list[1].enabled).toBe(false);
    expect(next[0]).toBe(list[0]);
  });
});

// --- U7 clause 2 (#42): failures show fixed words per typed code ---
describe("U7 clause 2 (#42): orgsErrorMessage", () => {
  const table: Array<[string, string]> = [
    ["GhMissing", "The GitHub CLI isn't installed. (GhMissing)"],
    ["NotAuthenticated", "gh isn't signed in. Run gh auth login, then try again. (NotAuthenticated)"],
    ["RateLimited", "GitHub's rate limit is used up. Try again after it resets. (RateLimited)"],
    ["Network", "Couldn't reach GitHub. Check your connection. (Network)"],
    ["GraphQl", "GitHub returned an error. (GraphQl)"],
    ["Parse", "GitHub's reply couldn't be read. (Parse)"],
    ["Forbidden", "GitHub refused the request. (Forbidden)"],
    ["InvalidLogin", "GitHub returned an invalid login, so nothing was stored. (InvalidLogin)"],
    ["UnknownOrg", "That org is no longer stored. Refresh from GitHub. (UnknownOrg)"],
    ["AmbiguousOrg", "More than one stored org matches that name. (AmbiguousOrg)"],
    ["Database", "The local database couldn't be read or written. (Database)"],
  ];
  it.each(table)("%s", (code, text) => {
    expect(orgsErrorMessage(code)).toBe(text);
  });

  it.each([
    ["Unknown"],
    ["Kaboom"],
    ["fatal: gh: HTTP 502 token ghp_SECRET"],
    ["toString"],
    ["__proto__"],
    [null],
    [undefined],
    [{ code: "Network" }],
    [42],
  ])("%s gives the safe fixed message", (code) => {
    expect(orgsErrorMessage(code)).toBe("Something went wrong. (Unknown)");
  });
});

// --- U7 clause 3 (#42): nothing to sync with no org enabled; first-run steps ---
describe("U7 clause 3 (#42): anyOrgEnabled and firstRunSteps", () => {
  it.each([
    ["unknown list", null, null],
    ["not an array", "x", null],
    ["empty", [], false],
    ["none enabled", [{ login: "a", enabled: false }], false],
    ["truthy but not true", [{ login: "a", enabled: "yes" }], false],
    ["one enabled", [{ login: "a", enabled: false }, { login: "b", enabled: true }], true],
  ])("%s", (_n, orgs, want) => {
    expect(anyOrgEnabled(orgs)).toBe(want);
  });

  const steps = (i: Parameters<typeof firstRunSteps>[0]) => firstRunSteps(i).map((s) => s.state);
  it.each([
    ["nothing done", { ghState: "loading" }, ["current", "todo", "todo"]],
    ["gh ok, no org", { ghState: "ok", enabledCount: 0 }, ["done", "current", "todo"]],
    ["gh ok, org picked", { ghState: "ok", enabledCount: 2, runPhase: "idle" }, ["done", "done", "current"]],
    ["syncing", { ghState: "ok", enabledCount: 2, runPhase: "syncing" }, ["done", "done", "current"]],
    ["all done", { ghState: "ok", enabledCount: 1, runPhase: "done" }, ["done", "done", "done"]],
    ["gh broken but orgs picked", { ghState: "unauthenticated", enabledCount: 3 }, ["current", "done", "todo"]],
    ["NaN count", { ghState: "ok", enabledCount: NaN }, ["done", "current", "todo"]],
    ["null input", null, ["current", "todo", "todo"]],
  ] as const)("%s", (_n, input, want) => {
    expect(steps(input as never)).toEqual(want);
  });

  it("reuses the status pieces' text", () => {
    const s = firstRunSteps({ ghState: "ok", ghTitle: "Authenticated as tomh", enabledCount: 1, runPhase: "syncing", runHeadline: "Syncing 1/3" });
    expect(s.map((x) => x.detail)).toEqual(["Authenticated as tomh", "1 org enabled", "Syncing 1/3"]);
  });
});
