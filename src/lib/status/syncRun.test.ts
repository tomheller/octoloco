// S9 / U19 (#41): the live sync run reducer and its display.
import { describe, expect, it } from "vitest";
import {
  DEFAULT_STALE_MS,
  initialSyncRun,
  syncRunReducer,
  syncRunView,
  type SyncRunAction,
  type SyncRunState,
} from "./syncRun";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
const T0 = Date.UTC(2026, 10, 18, 14, 0);

const prog = (org: unknown, done: unknown, total: unknown, at: number, extra: Record<string, unknown> = {}): SyncRunAction => ({
  type: "progress",
  payload: { org, done, total, prs: 1, failed: 0, error: null, ...extra },
  at,
});
const doneEv = (orgs: unknown[], at: number, extra: Record<string, unknown> = {}): SyncRunAction => ({
  type: "done",
  payload: { ok: true, started_at: "2026-11-18T14:00:00Z", finished_at: "2026-11-18T14:01:00Z", error: null, orgs, ...extra },
  at,
});
const org = (name: string, ok = true, error: unknown = null, prs = 3) => ({ org: name, ok, prs, error });
const fold = (actions: SyncRunAction[], s: SyncRunState = initialSyncRun) => actions.reduce(syncRunReducer, s);
const view = (s: SyncRunState) => syncRunView(s, utc);

// --- U17 clause 3 (#41): progress events drive Syncing n/N ---
describe("U17 clause 3 (#41): progress drives Syncing n/N", () => {
  const table: Array<[string, SyncRunAction[], string]> = [
    ["idle before any event", [], "No sync this session yet."],
    ["first progress", [prog("acme", 1, 3, T0)], "Syncing 1/3"],
    ["second progress", [prog("acme", 1, 3, T0), prog("beta", 2, 3, T0 + 1)], "Syncing 2/3"],
    ["N/N before done stays syncing", [prog("a", 1, 2, T0), prog("b", 2, 2, T0 + 1)], "Syncing 2/2"],
    ["duplicate progress is idempotent", [prog("acme", 1, 3, T0), prog("acme", 1, 3, T0 + 1)], "Syncing 1/3"],
    ["out-of-order progress never goes backwards", [prog("b", 2, 3, T0), prog("a", 1, 3, T0 + 1)], "Syncing 2/3"],
    ["n > N clamps to N", [prog("a", 9, 3, T0)], "Syncing 3/3"],
    ["NaN counts fall back to orgs seen", [prog("a", NaN, NaN, T0), prog("b", NaN, NaN, T0 + 1)], "Syncing"],
    ["NaN done with a total uses orgs seen", [prog("a", NaN, 4, T0), prog("b", "x", 4, T0 + 1)], "Syncing 2/4"],
    ["negative counts", [prog("a", -1, 3, T0)], "Syncing 1/3"],
    ["huge total is ignored", [prog("a", 1, 1e12, T0)], "Syncing"],
    ["later valid total replaces a bad one", [prog("a", 1, -1, T0), prog("b", 2, 5, T0 + 1)], "Syncing 2/5"],
  ];
  it.each(table)("%s", (_n, actions, headline) => {
    expect(view(fold(actions)).headline).toBe(headline);
  });
});

// --- U17 clause 3 (#41): the done event lists each org with its error code only ---
describe("U17 clause 3 (#41): done lists each org's result", () => {
  it("lists ok orgs with PR counts and failed orgs with their typed code", () => {
    const s = fold([
      prog("acme", 1, 3, T0),
      doneEv([org("acme"), org("lumen-labs", false, "Forbidden"), org("beta", false, "RateLimited")], T0 + 10, { ok: false }),
    ]);
    const v = view(s);
    expect(v.headline).toBe("Synced at 14:01: 2 of 3 orgs failed");
    expect(v.tone).toBe("attn");
    expect(v.rows).toEqual([
      { org: "acme", ok: true, prs: 3, error: null },
      { org: "lumen-labs", ok: false, prs: 0, error: "Forbidden" },
      { org: "beta", ok: false, prs: 0, error: "RateLimited" },
    ]);
  });

  it("all ok", () => {
    const v = view(fold([doneEv([org("acme")], T0)]));
    expect(v.headline).toBe("Synced at 14:01");
    expect(v.tone).toBe("ok");
  });

  it.each([
    ["raw text", "fatal: database is locked at /home/tom/.local/octoloco.db"],
    ["unknown code", "Kaboom"],
    ["object", { message: "boom" }],
  ])("a run-level error given as %s renders as Unknown", (_n, err) => {
    const v = view(fold([doneEv([], T0, { ok: false, error: err })]));
    expect(v.headline).toBe("Sync failed at 14:01 (Unknown)");
    expect(JSON.stringify(v)).not.toMatch(/fatal|database is locked|Kaboom|boom/);
  });

  it("a run-level error shows its code", () => {
    expect(view(fold([doneEv([], T0, { ok: false, error: "Database" })])).headline).toBe("Sync failed at 14:01 (Database)");
  });

  it.each([
    ["unknown code", "Kaboom", "Unknown"],
    ["raw text", "error: HTTP 403 for https://api.github.com?token=ghp_x", "Unknown"],
    ["object code", { Code: "Forbidden" }, "Forbidden"],
    ["failed without a code", null, "Unknown"],
  ])("org error: %s -> %s", (_n, err, want) => {
    const v = view(fold([doneEv([org("acme", false, err)], T0, { ok: false })]));
    expect(v.rows[0].error).toBe(want);
    expect(JSON.stringify(v)).not.toContain("ghp_");
  });

  it("odd org names, duplicates and junk rows are sanitised", () => {
    const v = view(
      fold([doneEv([org("acme"), org("acme"), null, 7, org("<img src=x>", false, "Network"), { org: "x", ok: "yes", prs: NaN }], T0)]),
    );
    expect(v.rows).toEqual([
      { org: "acme", ok: true, prs: 3, error: null },
      { org: "(unnamed org)", ok: false, prs: 0, error: "Network" },
      { org: "x", ok: false, prs: 0, error: "Unknown" },
    ]);
  });

  it("an ok flag with a failed org is still reported as a failure", () => {
    expect(view(fold([doneEv([org("a", false, "Network")], T0, { ok: true })])).tone).toBe("attn");
  });
});

// --- U17 clause 3 (#41): missed, duplicate and out-of-order done events ---
describe("U17 clause 3 (#41): Syncing never sticks", () => {
  it("a missed done event stalls after the staleness timeout (injected clock)", () => {
    let s = fold([prog("a", 1, 3, T0)]);
    s = syncRunReducer(s, { type: "tick", at: T0 + DEFAULT_STALE_MS - 1 });
    expect(view(s).headline).toBe("Syncing 1/3");
    s = syncRunReducer(s, { type: "tick", at: T0 + DEFAULT_STALE_MS });
    expect(s.phase).toBe("stalled");
    expect(view(s).headline).toBe("No sync update since 14:00; the run may have stopped.");
  });

  it("a custom staleMs is honoured; bad values fall back to the default", () => {
    const s = fold([prog("a", 1, 3, T0)]);
    expect(syncRunReducer(s, { type: "tick", at: T0 + 1000, staleMs: 1000 }).phase).toBe("stalled");
    expect(syncRunReducer(s, { type: "tick", at: T0 + 1000, staleMs: NaN }).phase).toBe("syncing");
    expect(syncRunReducer(s, { type: "tick", at: T0 + 1000, staleMs: -5 }).phase).toBe("syncing");
  });

  it("each progress resets the staleness clock", () => {
    let s = fold([prog("a", 1, 3, T0), prog("b", 2, 3, T0 + DEFAULT_STALE_MS - 10)]);
    s = syncRunReducer(s, { type: "tick", at: T0 + DEFAULT_STALE_MS + 10 });
    expect(s.phase).toBe("syncing");
  });

  it("a stalled run resumes on progress and finishes on done", () => {
    let s = fold([prog("a", 1, 3, T0), { type: "tick", at: T0 + DEFAULT_STALE_MS }]);
    expect(s.phase).toBe("stalled");
    s = syncRunReducer(s, prog("b", 2, 3, T0 + DEFAULT_STALE_MS + 1));
    expect(view(s).headline).toBe("Syncing 2/3");
    s = syncRunReducer(s, doneEv([org("a"), org("b"), org("c")], T0 + DEFAULT_STALE_MS + 2));
    expect(s.phase).toBe("done");
  });

  it("ticks never stall an idle or done run", () => {
    expect(syncRunReducer(initialSyncRun, { type: "tick", at: T0 + 1e9 }).phase).toBe("idle");
    const d = fold([doneEv([org("a")], T0)]);
    expect(syncRunReducer(d, { type: "tick", at: T0 + 1e9 }).phase).toBe("done");
  });

  it("a duplicate done is harmless", () => {
    const once = fold([prog("a", 1, 1, T0), doneEv([org("a")], T0 + 1)]);
    const twice = syncRunReducer(once, doneEv([org("a")], T0 + 2));
    expect(view(twice)).toEqual(view(once));
  });

  // The backend sends a run's progress in order, then its done once
  // (run_sync_with), so any progress after a done belongs to a new run.
  // Manual refresh and refocus have no cooldown: a new run can start at once.
  it.each([0, 1, 1000, 3000, 4999, 5000, 60_000])("a new two-org run %sms after a done shows Syncing 1/2 at its first progress", (gap) => {
    let s = fold([prog("a", 1, 2, T0), prog("b", 2, 2, T0 + 1), doneEv([org("a"), org("b")], T0 + 2)]);
    s = syncRunReducer(s, prog("a", 1, 2, T0 + 2 + gap));
    expect(s.phase).toBe("syncing");
    expect(view(s).headline).toBe("Syncing 1/2");
    s = syncRunReducer(s, prog("b", 2, 2, T0 + 3 + gap));
    expect(view(s).headline).toBe("Syncing 2/2");
  });

  it.each([0, 1000, 4999])("a new one-org run %sms after a done shows Syncing 1/1", (gap) => {
    const s = fold([prog("a", 1, 1, T0), doneEv([org("a")], T0 + 1), prog("a", 1, 1, T0 + 1 + gap)]);
    expect(s.phase).toBe("syncing");
    expect(view(s).headline).toBe("Syncing 1/1");
  });

  it("a progress after done always starts a fresh run with counts reset", () => {
    const s = fold([
      prog("a", 3, 3, T0, { failed: 2 }),
      prog("b", 3, 3, T0 + 1),
      prog("c", 3, 3, T0 + 2),
      doneEv([org("a", false, "Network"), org("b", false, "Network"), org("c")], T0 + 3, { ok: false }),
      prog("c", 1, 5, T0 + 4),
    ]);
    expect(s.phase).toBe("syncing");
    expect(s.done).toBe(1);
    expect(s.total).toBe(5);
    expect(s.failed).toBe(0);
    expect(s.seen).toEqual(["c"]);
    expect(s.result).toBeNull();
    expect(s.startedAt).toBe(T0 + 4);
    expect(view(s)).toEqual({ headline: "Syncing 1/5", tone: "needs", rows: [] });
  });

  it("a fresh run's smaller total is not capped by the old run", () => {
    const s = fold([prog("a", 4, 4, T0), doneEv([org("a")], T0 + 1), prog("a", 1, 2, T0 + 2)]);
    expect(view(s).headline).toBe("Syncing 1/2");
  });
});

// --- U17 clause 3 (#41): hostile actions ---
describe("U17 clause 3 (#41): hostile actions never throw", () => {
  it.each([
    ["null action", null],
    ["no time", { type: "progress", payload: { org: "a", done: 1, total: 2 } }],
    ["NaN time", { type: "tick", at: NaN }],
    ["payload null", { type: "progress", payload: null, at: T0 }],
    ["payload string", { type: "done", payload: "boom", at: T0 }],
    ["unknown type", { type: "explode", payload: {}, at: T0 }],
  ])("%s leaves the state unchanged", (_n, a) => {
    expect(syncRunReducer(initialSyncRun, a as SyncRunAction)).toBe(initialSyncRun);
  });

  it("a null state is treated as idle", () => {
    expect(syncRunReducer(null as unknown as SyncRunState, prog("a", 1, 2, T0)).phase).toBe("syncing");
    expect(syncRunView(null as unknown as SyncRunState).headline).toBe("No sync this session yet.");
  });

  it("a throwing formatter drops the time", () => {
    const s = fold([doneEv([org("a")], T0)]);
    expect(
      syncRunView(s, () => {
        throw new Error("tz");
      }).headline,
    ).toBe("Synced");
  });
});

// --- S9 clause 1 (#56): Detail-phase events never become an org; detail progress is separate ---
describe("S9 clause 1 (#56): Detail progress is kept apart from per-org progress", () => {
  const det = (done: unknown, total: unknown, at: number, extra: Record<string, unknown> = {}): SyncRunAction =>
    prog("", done, total, at, { phase: "Detail", ...extra });
  const disc = (o: string, done: number, total: number, at: number) => prog(o, done, total, at, { phase: "Discovery" });

  it("clause 1: Detail events after discovery add no unnamed org to seen", () => {
    const s = fold([disc("acme", 1, 2, T0), disc("beta", 2, 2, T0 + 1), det(1, 5, T0 + 2), det(2, 5, T0 + 3)]);
    expect(s.seen).toEqual(["acme", "beta"]);
    expect(s.seen).not.toContain("(unnamed org)");
    expect(s.done).toBe(2);
    expect(s.total).toBe(2);
    expect(s.failed).toBe(0);
  });

  it("clause 1: Detail counts (batches) are exposed as detail progress, not org counts", () => {
    const s = fold([disc("acme", 1, 3, T0), det(2, 7, T0 + 1, { failed: 1 })]);
    expect(s.detail).toEqual({ done: 2, total: 7, failed: 1 });
    expect(s.done).toBe(1);
    expect(s.total).toBe(3);
    expect(s.failed).toBe(0);
    const v = view(s);
    expect(v.headline).toBe("Syncing 1/3");
    expect(v.detail).toBe("PR details: batch 2/7");
  });

  it("clause 1: a run that starts with a Detail event has no seen org and no org total", () => {
    const s = fold([det(1, 4, T0)]);
    expect(s.phase).toBe("syncing");
    expect(s.seen).toEqual([]);
    expect(s.done).toBe(0);
    expect(s.total).toBeNull();
    expect(s.detail).toEqual({ done: 1, total: 4, failed: 0 });
    expect(view(s).headline).toBe("Syncing");
  });

  it("clause 1: detail progress never goes backwards and clamps n > N", () => {
    expect(fold([det(3, 5, T0), det(1, 5, T0 + 1)]).detail).toEqual({ done: 3, total: 5, failed: 0 });
    expect(fold([det(9, 5, T0)]).detail?.done).toBe(5);
  });

  it("clause 1: an unknown phase is not an org either; it only keeps the run alive", () => {
    const s = fold([disc("acme", 1, 2, T0), prog("", 1, 9, T0 + 5, { phase: "Mystery" })]);
    expect(s.seen).toEqual(["acme"]);
    expect(s.total).toBe(2);
    expect(s.detail).toBeNull();
    expect(s.lastEventAt).toBe(T0 + 5);
  });

  it("clause 1: Detail events keep a run from stalling", () => {
    const s = fold([disc("acme", 1, 1, T0), det(1, 2, T0 + 50_000), { type: "tick", at: T0 + 100_000, staleMs: 60_000 }]);
    expect(s.phase).toBe("syncing");
  });

  it("clause 1: done keeps detail_prs and detail_error; a detail failure is called out", () => {
    const ok = fold([det(1, 1, T0), doneEv([org("acme")], T0 + 1, { detail_prs: 12, detail_error: null })]);
    expect(ok.result?.detail).toEqual({ prs: 12, error: null });
    expect(view(ok)).toMatchObject({ headline: "Synced at 14:01", tone: "ok", detail: "PR details: 12 PRs updated" });
    const bad = fold([doneEv([org("acme")], T0 + 1, { ok: false, detail_prs: 0, detail_error: "RateLimited" })]);
    expect(view(bad)).toMatchObject({ headline: "Synced at 14:01; PR details failed (RateLimited)", tone: "attn" });
    expect(view(bad).rows.map((r) => r.org)).toEqual(["acme"]);
  });

  it("clause 1: a new run after done clears the previous run's detail progress", () => {
    const s = fold([det(2, 2, T0), doneEv([org("acme")], T0 + 1), disc("acme", 1, 1, T0 + 2)]);
    expect(s.detail).toBeNull();
    expect(view(s).detail).toBeUndefined();
  });
});

// --- U7 clause 2 (#56): Discovery-only runs and old payloads render exactly as before ---
describe("U7 clause 2 (#56): Discovery-only and phase-less payloads render as before", () => {
  const runs: Array<[string, SyncRunAction[]]> = [
    ["progress mid-run", [prog("acme", 1, 3, T0), prog("beta", 2, 3, T0 + 1)]],
    ["N/N before done", [prog("a", 1, 2, T0), prog("b", 2, 2, T0 + 1)]],
    ["done all ok", [prog("acme", 1, 1, T0), doneEv([org("acme")], T0 + 2)]],
    ["done with a failed org", [prog("acme", 1, 2, T0), doneEv([org("acme"), org("beta", false, "Forbidden")], T0 + 2, { ok: false })]],
    ["done with a run error", [doneEv([], T0 + 2, { ok: false, error: "Database" })]],
  ];
  const withPhase = (as: SyncRunAction[]): SyncRunAction[] =>
    as.map((a) => (a.type === "progress" ? { ...a, payload: { ...(a.payload as object), phase: "Discovery" } } : a));
  const withZeroDetail = (as: SyncRunAction[]): SyncRunAction[] =>
    as.map((a) => (a.type === "done" ? { ...a, payload: { ...(a.payload as object), detail_prs: 0, detail_error: null } } : a));
  const expected: Record<string, [string, string]> = {
    "progress mid-run": ["Syncing 2/3", "needs"],
    "N/N before done": ["Syncing 2/2", "needs"],
    "done all ok": ["Synced at 14:01", "ok"],
    "done with a failed org": ["Synced at 14:01: 1 of 2 orgs failed", "attn"],
    "done with a run error": ["Sync failed at 14:01 (Database)", "attn"],
  };

  it.each(runs)("clause 2: old payload without phase (%s): same headline, tone, seen and no detail line", (name, as) => {
    const s = fold(as);
    const v = view(s);
    expect([v.headline, v.tone]).toEqual(expected[name]);
    expect(v).not.toHaveProperty("detail");
    expect(s.detail).toBeNull();
    expect(s.seen).not.toContain("(unnamed org)");
  });

  it.each(runs)("clause 2: phase Discovery (%s) renders identically to the old payload", (_n, as) => {
    const old = fold(as);
    const now = fold(withPhase(as));
    expect(view(now)).toEqual(view(old));
    expect(now.seen).toEqual(old.seen);
    expect([now.done, now.total, now.failed]).toEqual([old.done, old.total, old.failed]);
  });

  it.each(runs)("clause 2: a Discovery-only run with detail_prs 0 keeps the same headline and tone (%s)", (_n, as) => {
    const old = view(fold(as));
    const now = view(fold(withZeroDetail(withPhase(as))));
    expect([now.headline, now.tone, now.rows]).toEqual([old.headline, old.tone, old.rows]);
  });
});

// --- U19 clause 1 (#57): Sweep progress is kept apart from per-org progress ---
describe("U19 clause 1 (#57): Sweep batches never become an org count", () => {
  const sw = (done: unknown, total: unknown, at: number) => prog("", done, total, at, { phase: "Sweep" });

  it("clause 1: Sweep events feed their own progress line, not seen/done/total", () => {
    const s = fold([prog("acme", 1, 2, T0, { phase: "Discovery" }), sw(1, 4, T0 + 1), sw(2, 4, T0 + 2)]);
    expect(s.seen).toEqual(["acme"]);
    expect([s.done, s.total, s.failed]).toEqual([1, 2, 0]);
    expect(s.sweep).toEqual({ done: 2, total: 4, failed: 0 });
    expect(view(s)).toMatchObject({ headline: "Syncing 1/2", sweep: "Closed-PR sweep: batch 2/4" });
  });

  it("clause 1: a run that starts with a Sweep event has no org total and no unnamed org", () => {
    const s = fold([sw(1, 3, T0)]);
    expect(s.seen).toEqual([]);
    expect(s.total).toBeNull();
    expect(view(s).headline).toBe("Syncing");
    expect(view(s).headline).not.toMatch(/\d+\/\d+/);
  });
});

// --- U19 clause 2 (#57): org failures and a detail failure are both named ---
describe("U19 clause 2 (#57): the headline names org failures and a detail failure together", () => {
  it("clause 2: some orgs fail and detail fails: headline names both", () => {
    const s = fold([doneEv([org("acme"), org("beta", false, "Forbidden")], T0 + 1, { ok: false, detail_prs: 0, detail_error: "RateLimited" })]);
    const v = view(s);
    expect(v.headline).toBe("Synced at 14:01: 1 of 2 orgs failed; PR details failed (RateLimited)");
    expect(v.tone).toBe("attn");
    expect(v.rows.map((r) => [r.org, r.error])).toEqual([["acme", null], ["beta", "Forbidden"]]);
  });

  it("clause 2: a run error and a detail failure are both named", () => {
    const v = view(fold([doneEv([], T0 + 1, { ok: false, error: "Database", detail_error: "Network" })]));
    expect(v.headline).toBe("Sync failed at 14:01 (Database); PR details failed (Network)");
  });

  it("clause 2: org failures alone and detail failure alone keep their earlier headlines", () => {
    expect(view(fold([doneEv([org("acme"), org("beta", false, "Forbidden")], T0 + 1, { ok: false, detail_prs: 3, detail_error: null })])).headline).toBe(
      "Synced at 14:01: 1 of 2 orgs failed",
    );
    expect(view(fold([doneEv([org("acme")], T0 + 1, { ok: false, detail_error: "Parse" })])).headline).toBe("Synced at 14:01; PR details failed (Parse)");
  });
});

// --- U19 clause 3 (#57): hostile detail_error / sweep_error render only an allow-listed code or Unknown ---
describe("U19 clause 3 (#57): hostile detail_error and sweep_error never reach the headline", () => {
  const token = "ghp_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8";
  const hostile: Array<[string, unknown, string]> = [
    ["html", "<img src=x onerror=alert(1)>", "Unknown"],
    ["5000 characters", "x".repeat(5000), "Unknown"],
    ["token-shaped text", token, "Unknown"],
    ["object with a non-code field", { message: `bad creds ${token}` }, "Unknown"],
    ["object with an unknown Code", { Code: "<script>" }, "Unknown"],
    ["object with a code plus a non-code field", { Code: "Network", message: token }, "Network"],
    ["number", 42, "Unknown"],
    ["allow-listed string", "Forbidden", "Forbidden"],
  ];
  const ALLOWED = /\((GhMissing|NotAuthenticated|RateLimited|Network|GraphQl|Parse|Forbidden|MissingNodeId|Database|Unknown)\)$/;

  it.each(hostile)("clause 3: detail_error %s renders only an allow-listed code or Unknown", (_n, bad, shown) => {
    for (const orgs of [[org("acme")], [org("acme"), org("beta", false, "Forbidden")]]) {
      const v = view(fold([doneEv(orgs, T0 + 1, { ok: false, detail_prs: 0, detail_error: bad })]));
      expect(v.headline.endsWith(`PR details failed (${shown})`)).toBe(true);
      expect(v.headline).toMatch(ALLOWED);
      expect(v.headline.length).toBeLessThan(120);
      for (const leak of ["<", "ghp_", "xxxxxxxx", "bad creds", "script"]) expect(v.headline).not.toContain(leak);
      expect(JSON.stringify(v)).not.toContain("ghp_");
    }
  });

  it.each(hostile)("clause 3: sweep_error %s renders only an allow-listed code or Unknown", (_n, bad, shown) => {
    const v = view(fold([doneEv([org("acme")], T0 + 1, { detail_prs: 1, sweep_ran: true, sweep_closed: 0, sweep_unverifiable: 0, sweep_error: bad })]));
    expect(v.headline).toBe("Synced at 14:01");
    expect(v.sweep).toBe(`Closed-PR sweep failed (${shown})`);
    expect(JSON.stringify(v)).not.toContain("ghp_");
    expect(JSON.stringify(v)).not.toContain("<");
  });

  it("clause 3: sweep results are additive: shown only when sweep_ran is true", () => {
    const ran = view(fold([doneEv([org("acme")], T0 + 1, { sweep_ran: true, sweep_closed: 3, sweep_unverifiable: 1, sweep_error: null })]));
    expect(ran).toMatchObject({ headline: "Synced at 14:01", tone: "ok", sweep: "Closed-PR sweep: 3 PRs closed, 1 unverifiable" });
    for (const extra of [{}, { sweep_ran: false, sweep_closed: 3, sweep_unverifiable: 1 }, { sweep_ran: "yes", sweep_error: "Network" }]) {
      const v = view(fold([doneEv([org("acme")], T0 + 1, extra)]));
      expect(v).not.toHaveProperty("sweep");
      expect(v.headline).toBe("Synced at 14:01");
    }
  });
});
