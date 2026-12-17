// U7 / S5 (#42): org picker view model, pure.
import { describe, expect, it } from "vitest";
import { anyOrgEnabled, firstRunSteps, firstSyncStep, orgListView, orgsErrorMessage, withEnabled, type RunResultIn } from "./picker";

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

// --- U7 clause 1 (#42): a failed refresh_orgs shows fixed words per typed code ---
describe("U7 clause 1 (#42): orgsErrorMessage", () => {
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


// --- U7 clause 2 (#42): nothing to sync with no org enabled ---
describe("U7 clause 2 (#42): anyOrgEnabled", () => {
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
});

// --- U7 clause 3 (#42): the first-run sync step: todo, current, done, attention ---
describe("U7 clause 3 (#42): firstSyncStep", () => {
  const org = (login: string, ok = true) => ({ org: login, ok, prs: ok ? 1 : 0, error: ok ? null : "Forbidden" });
  const res = (orgs: unknown[], over: Partial<RunResultIn> = {}): RunResultIn => ({
    ok: orgs.every((o) => (o as { ok?: boolean } | null)?.ok !== false),
    error: null,
    orgs,
    ...over,
  });
  const table: Array<[string, unknown[], string, RunResultIn | null, string]> = [
    // no org enabled -> todo, whatever ran
    ["no org, nothing ran", [], "idle", null, "todo"],
    ["no org, empty-org ok run", [], "done", res([]), "todo"],
    ["no org, failed run", [], "done", res([], { ok: false, error: "Database" }), "todo"],
    ["no org, stalled", [], "stalled", null, "todo"],
    ["blank logins do not count", ["", "  "], "done", res([org("a")]), "todo"],
    // enabled, no covering run -> current
    ["enabled, nothing ran", ["acme"], "idle", null, "current"],
    ["enabled, run in flight", ["acme"], "syncing", null, "current"],
    ["(a) empty-org ok run then enable", ["acme"], "done", res([]), "current"],
    ["run covered only disabled orgs", ["acme"], "done", res([org("old")]), "current"],
    ["(b) run covered A, now only B enabled", ["beta"], "done", res([org("acme")]), "current"],
    ["partial coverage: A covered, A and B enabled", ["acme", "beta"], "done", res([org("acme")]), "current"],
    // covered everything, all ok -> done
    ["covered the one enabled org", ["acme"], "done", res([org("acme")]), "done"],
    ["covered both enabled orgs", ["acme", "beta"], "done", res([org("acme"), org("beta")]), "done"],
    ["covered enabled plus a disabled one", ["acme"], "done", res([org("acme"), org("old")]), "done"],
    ["case-insensitive login match", ["Acme"], "done", res([org("acme")]), "done"],
    ["case-insensitive login match (run reports upper case)", ["acme"], "done", res([org("ACME")]), "done"],
    ["failed org no longer enabled is ignored", ["acme"], "done", res([org("acme"), org("gone", false)]), "done"],
    // failures -> attention
    // coverage first: a run that covered no enabled org is never a failure
    ["run-level error, no coverage (empty-org run)", ["acme"], "done", res([], { ok: false, error: "Database" }), "current"],
    ["run-level error, no coverage, ok:true", ["acme"], "done", res([], { ok: true, error: "Database" }), "current"],
    ["run-level error, only a disabled org covered", ["acme"], "done", res([org("old")], { ok: false, error: "Network" }), "current"],
    ["ok:false, no error, no coverage", ["acme"], "done", res([], { ok: false }), "current"],
    ["run-level error, partial coverage", ["acme", "beta"], "done", res([org("acme")], { ok: false, error: "Database" }), "attention"],
    ["run-level error with coverage", ["acme"], "done", res([org("acme")], { ok: false, error: "Network" }), "attention"],
    ["enabled org failed", ["acme"], "done", res([org("acme", false)]), "attention"],
    ["one of two enabled failed", ["acme", "beta"], "done", res([org("acme"), org("beta", false)]), "attention"],
    ["enabled failed, other not covered", ["acme", "beta"], "done", res([org("acme", false)]), "attention"],
    ["ok:false unexplained with coverage", ["acme"], "done", res([org("acme")], { ok: false }), "attention"],
    ["stalled run", ["acme"], "stalled", null, "attention"],
    ["stalled run that covered nothing", ["acme"], "stalled", res([]), "attention"],
    // hostile
    ["result not an object", ["acme"], "done", "boom" as never, "current"],
    ["orgs not an array", ["acme"], "done", { ok: true, error: null, orgs: "x" }, "current"],
    ["junk org rows", ["acme"], "done", res([null, 7, { ok: true }] as unknown[]), "current"],
    ["enabled not an array", "acme" as never, "done", res([org("acme")]), "todo"],
  ];
  it.each(table)("%s", (_n, enabled, phase, result, want) => {
    expect(firstSyncStep(enabled, phase, result)).toBe(want);
  });

  it.each([
    ["done stays done while a later run is in flight", "syncing", res([org("acme")]), "done"],
    ["attention turns current while a retry is in flight", "syncing", res([org("acme", false)]), "current"],
    ["partial coverage with a run in flight is current", "syncing", null, "current"],
    ["a stall beats an earlier done", "stalled", res([org("acme")]), "attention"],
  ] as const)("%s", (_n, phase, last, want) => {
    expect(firstSyncStep(["acme"], phase, last)).toBe(want);
  });

  it("a later ok run after a failed run is done (only the latest run counts)", () => {
    expect(firstSyncStep(["acme"], "done", res([org("acme", false)]))).toBe("attention");
    expect(firstSyncStep(["acme"], "done", res([org("acme")]))).toBe("done");
  });
});

describe("U7 clause 3 (#42): firstRunSteps", () => {
  const steps = (i: Parameters<typeof firstRunSteps>[0]) => firstRunSteps(i).map((s) => [s.state, s.detail]);
  const ok = { ok: true, error: null, orgs: [{ org: "acme", ok: true }] };

  it.each([
    ["nothing done", { ghState: "loading" }, [["current", "Not checked yet"], ["todo", "No org enabled yet"], ["todo", "Waiting for an enabled org"]]],
    ["gh ok, no org", { ghState: "ok", ghTitle: "Authenticated as tosca", enabledLogins: [] }, [["done", "Authenticated as tosca"], ["current", "No org enabled yet"], ["todo", "Waiting for an enabled org"]]],
    [
      "empty-org run before picking",
      { ghState: "ok", enabledLogins: [], runPhase: "done", runHeadline: "Synced at 15:00", runResult: { ok: true, error: null, orgs: [] } },
      [["done", "Not checked yet"], ["current", "No org enabled yet"], ["todo", "Waiting for an enabled org"]],
    ],
    [
      "empty-org run, then an org enabled: waiting, no warning",
      { ghState: "ok", enabledLogins: ["acme"], runPhase: "done", runHeadline: "Synced at 15:00", runResult: { ok: true, error: null, orgs: [] } },
      [["done", "Not checked yet"], ["done", "1 org enabled"], ["current", "Waiting for first sync"]],
    ],
    [
      "syncing shows the headline",
      { ghState: "ok", enabledLogins: ["acme", "beta"], runPhase: "syncing", runHeadline: "Syncing 1/2" },
      [["done", "Not checked yet"], ["done", "2 orgs enabled"], ["current", "Syncing 1/2"]],
    ],
    [
      "done",
      { ghState: "ok", enabledLogins: ["acme"], runPhase: "done", runHeadline: "Synced at 15:00", finishedTime: "15:00", runResult: ok },
      [["done", "Not checked yet"], ["done", "1 org enabled"], ["done", "Synced at 15:00"]],
    ],
    [
      "failed",
      {
        ghState: "ok",
        enabledLogins: ["acme"],
        runPhase: "done",
        runHeadline: "Sync failed at 15:00 (Database)",
        finishedTime: "15:00",
        runResult: { ok: false, error: "Database", orgs: [{ org: "acme", ok: true }] },
      },
      [["done", "Not checked yet"], ["done", "1 org enabled"], ["attention", "Sync failed at 15:00 (Database)"]],
    ],
    [
      "duplicate logins by case count once",
      { ghState: "ok", enabledLogins: ["acme", "ACME"], runPhase: "done", runResult: ok },
      [["done", "Not checked yet"], ["done", "1 org enabled"], ["done", "Synced"]],
    ],
    ["null input", null, [["current", "Not checked yet"], ["todo", "No org enabled yet"], ["todo", "Waiting for an enabled org"]]],
  ] as const)("%s", (_n, input, want) => {
    expect(steps(input as never)).toEqual(want);
  });
});

// --- U7 clause 3 (#42): brute-force comparison with a reference written from the clause text ---
describe("U7 clause 3 (#42): firstSyncStep matches the clause over every combination", () => {
  // The clause: todo while no org is enabled; current once one is until a
  // successful run covered every enabled org; done after that run and still
  // done while a later run is in flight; attention after a failed run that
  // covered an enabled org, a failed enabled org, or a stalled run; a run that
  // covered none of the enabled orgs never counts as done or as a failure,
  // even with a run-level error. A failed org no longer enabled is ignored, so
  // an ok:false explained only by such an org is not a failure.
  type Outcome = "absent" | "ok" | "failed";
  type Last = { ok: boolean; error: string | null; per: Record<"a" | "b", Outcome> } | null;

  function reference(enabled: Array<"a" | "b">, phase: string, last: Last): string {
    if (enabled.length === 0) return "todo";
    if (phase === "stalled") return "attention";
    let finished: string;
    if (last === null) finished = "current";
    else {
      const covered = enabled.filter((o) => last.per[o] !== "absent");
      const failedEnabled = covered.some((o) => last.per[o] === "failed");
      const anyOrgFailed = (["a", "b"] as const).some((o) => last.per[o] === "failed");
      const runFailed = last.error !== null || (!last.ok && !anyOrgFailed);
      if (covered.length === 0) finished = "current";
      else if (failedEnabled || runFailed) finished = "attention";
      else if (covered.length === enabled.length) finished = "done";
      else finished = "current";
    }
    if (phase === "syncing" && finished !== "done") return "current";
    return finished;
  }

  const enabledSets: Array<Array<"a" | "b">> = [[], ["a"], ["b"], ["a", "b"]];
  const phases = ["idle", "syncing", "done", "stalled"];
  const outcomes: Outcome[] = ["absent", "ok", "failed"];
  const lasts: Last[] = [null];
  for (const ok of [true, false])
    for (const error of [null, "Database"])
      for (const a of outcomes) for (const b of outcomes) lasts.push({ ok, error, per: { a, b } });

  it("agrees on all combinations", () => {
    const mismatches: string[] = [];
    let n = 0;
    for (const enabled of enabledSets)
      for (const phase of phases)
        for (const last of lasts) {
          n++;
          const result =
            last === null
              ? null
              : {
                  ok: last.ok,
                  error: last.error,
                  orgs: (["a", "b"] as const)
                    .filter((o) => last.per[o] !== "absent")
                    .map((o) => ({ org: o, ok: last.per[o] === "ok", prs: 0, error: last.per[o] === "ok" ? null : "Forbidden" })),
                };
          const got = firstSyncStep(enabled, phase, result);
          const want = reference(enabled, phase, last);
          if (got !== want) mismatches.push(`${JSON.stringify({ enabled, phase, last })}: got ${got}, want ${want}`);
        }
    expect(n).toBe(4 * 4 * 37);
    expect(mismatches).toEqual([]);
  });
});

// --- #54: step 3's text agrees with its state ---
describe("U7 (#54): first-run step headlines match the step state", () => {
  const step3 = (i: Parameters<typeof firstRunSteps>[0]) => {
    const s = firstRunSteps({ ghState: "ok", runPhase: "done", finishedTime: "15:00", ...i })[2];
    return [s.state, s.detail];
  };
  const o = (org: string, ok = true) => ({ org, ok });

  it.each([
    ["unexplained ok:false run, no error, all enabled ok", { ok: false, error: null, orgs: [o("acme")] }, ["acme"]],
    ["unexplained ok:false, two orgs", { ok: false, error: null, orgs: [o("acme"), o("beta")] }, ["acme", "beta"]],
    ["unexplained ok:false, partial coverage", { ok: false, error: null, orgs: [o("acme")] }, ["acme", "beta"]],
    ["run-level error", { ok: false, error: "Database", orgs: [o("acme")] }, ["acme"]],
    ["run-level error with ok:true", { ok: true, error: "Network", orgs: [o("acme")] }, ["acme"]],
    ["an enabled org failed", { ok: false, error: null, orgs: [o("acme"), o("beta", false)] }, ["acme", "beta"]],
    ["an enabled org failed, ok:true claimed", { ok: true, error: null, orgs: [o("acme", false)] }, ["acme"]],
    ["unknown error text", { ok: false, error: "<b>raw</b> ghp_x", orgs: [o("acme")] }, ["acme"]],
  ] as const)("#54 clause 1: needs-attention never shows Synced: %s", (_n, runResult, enabledLogins) => {
    const [state, detail] = step3({ enabledLogins, runResult: runResult as RunResultIn });
    expect(state).toBe("attention");
    expect(detail).not.toMatch(/Synced/);
    expect(detail).toMatch(/failed/);
    expect(detail).not.toMatch(/<|ghp_/);
  });

  it("#54 clause 1: the texts name what failed", () => {
    expect(step3({ enabledLogins: ["acme"], runResult: { ok: false, error: null, orgs: [o("acme")] } })).toEqual(["attention", "Sync failed at 15:00"]);
    expect(step3({ enabledLogins: ["acme"], runResult: { ok: false, error: "Database", orgs: [o("acme")] } })).toEqual(["attention", "Sync failed at 15:00 (Database)"]);
    expect(step3({ enabledLogins: ["acme", "beta"], runResult: { ok: false, error: null, orgs: [o("acme"), o("beta", false)] } })).toEqual([
      "attention",
      "Sync at 15:00: 1 of 2 enabled orgs failed",
    ]);
    expect(step3({ enabledLogins: ["acme"], finishedTime: null, runResult: { ok: false, error: null, orgs: [o("acme")] } })).toEqual(["attention", "Sync failed"]);
  });

  it.each([
    ["a disabled org failed, ok:false", { ok: false, error: null, orgs: [o("acme"), o("old", false)] }],
    ["a disabled org failed, ok:true", { ok: true, error: null, orgs: [o("acme"), o("old", false)] }],
    ["two disabled orgs failed", { ok: false, error: null, orgs: [o("acme"), o("old", false), o("gone", false)] }],
    ["case differs", { ok: false, error: null, orgs: [o("ACME"), o("Old", false)] }],
  ] as const)("#54 clause 2: a done step never names a failed org that is no longer enabled: %s", (_n, runResult) => {
    const [state, detail] = step3({ enabledLogins: ["acme"], runResult: runResult as RunResultIn });
    expect(state).toBe("done");
    expect(detail).toBe("Synced at 15:00");
    expect(detail).not.toMatch(/fail|old|gone/i);
  });

  it("#54 clause 2: a done step still names a failed detail phase", () => {
    expect(step3({ enabledLogins: ["acme"], runResult: { ok: true, error: null, orgs: [o("acme")], detail: { error: "GraphQl" } } })).toEqual([
      "done",
      "Synced at 15:00; PR details failed (GraphQl)",
    ]);
  });

  it.each([
    ["empty-org run with a run-level error", { ok: false, error: "Database", orgs: [] }, "Last sync failed at 15:00 (Database); no enabled org synced yet"],
    ["empty-org run, unexplained ok:false", { ok: false, error: null, orgs: [] }, "Last sync failed at 15:00; no enabled org synced yet"],
    ["covered only a disabled org, with a run error", { ok: false, error: "Network", orgs: [o("old")] }, "Last sync failed at 15:00 (Network); no enabled org synced yet"],
  ] as const)("#54 clause 3: a failed run that covered no enabled org says it failed: %s", (_n, runResult, want) => {
    const [state, detail] = step3({ enabledLogins: ["acme"], runResult: runResult as RunResultIn });
    expect(state).toBe("current");
    expect(detail).toBe(want);
    expect(detail).not.toMatch(/Waiting for first sync/);
  });

  it("#54 clause 3: no run yet, or an ok run that covered no enabled org, still waits", () => {
    expect(step3({ enabledLogins: ["acme"], runResult: null })).toEqual(["current", "Waiting for first sync"]);
    expect(step3({ enabledLogins: ["acme"], runResult: { ok: true, error: null, orgs: [] } })).toEqual(["current", "Waiting for first sync"]);
    // ok:false explained only by a failed org that is no longer enabled is not a run failure.
    expect(step3({ enabledLogins: ["acme"], runResult: { ok: false, error: null, orgs: [o("old", false)] } })).toEqual(["current", "Waiting for first sync"]);
  });

  it("#54: a run in flight keeps the live headline", () => {
    expect(step3({ enabledLogins: ["acme"], runPhase: "syncing", runHeadline: "Syncing 1/1", runResult: { ok: false, error: "Database", orgs: [] } })).toEqual([
      "current",
      "Syncing 1/1",
    ]);
  });

  it("lists the account's own namespace first and marks it personal", () => {
    const v = orgListView([
      { login: "acme", enabled: false, personal: false },
      { login: "zed", enabled: false, personal: true },
      { login: "beta", enabled: true, personal: false },
    ]);
    expect(v.rows.map((r) => r.login)).toEqual(["zed", "acme", "beta"]);
    expect(v.rows[0].personal).toBe(true);
    expect(v.rows[1].personal).toBe(false);
  });
});
