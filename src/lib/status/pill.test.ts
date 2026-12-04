// U3 / U19 (#40): the title-bar pill comes from one pure function.
import { afterEach, describe, expect, it, vi } from "vitest";
import { PILL_PRIORITY, localHhMm, statusPill, type PillInput, type SyncEventIn } from "./pill";
import { DEFAULT_STALE_MS, initialSyncRun, syncRunReducer, type SyncRunState } from "./syncRun";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
const NOW = Date.UTC(2026, 10, 18, 14, 30);
const secs = (h: number, m: number) => Date.UTC(2026, 10, 18, h, m) / 1000;

const okGh = (over: Record<string, unknown> = {}) => ({
  ok: {
    installed: true,
    authenticated: true,
    user: "tosca",
    scopes: ["repo", "read:org"],
    has_read_org: true,
    rate_limits: [
      { resource: "core", remaining: 4999, limit: 5000, reset: secs(15, 0) },
      { resource: "graphql", remaining: 4000, limit: 5000, reset: secs(15, 0) },
    ],
    ...over,
  },
});
const exhausted = (resetH: number, resetM: number) =>
  okGh({ rate_limits: [{ resource: "graphql", remaining: 0, limit: 5000, reset: secs(resetH, resetM) }] });
const scope = (last_success: string | null, last_error: unknown = null) => ({
  scope: "sync",
  last_started: last_success,
  last_success,
  last_error,
});
const progress = (done: unknown, total: unknown): SyncEventIn => ({
  type: "progress",
  payload: { org: "acme", done, total, prs: 3, failed: 0, error: null },
});
const done = (ok = true, error: unknown = null, finished_at = "2026-11-18T14:20:00Z"): SyncEventIn => ({
  type: "done",
  payload: { ok, started_at: "2026-11-18T14:19:00Z", finished_at, error, orgs: [] },
});

const run = (i: PillInput) => statusPill({ now: NOW, formatTime: utc, online: true, ...i });

// --- U3 clause 2 (#40): every state, table-driven ---
describe("U3 clause 2 (#40): statusPill maps inputs to exactly one state", () => {
  const table: Array<[string, PillInput, string, string]> = [
    ["synced: gh ok, no events", { gh: okGh(), scopes: [scope("2026-11-18T14:02:00Z")] }, "synced", "Synced"],
    ["synced: last event is done", { gh: okGh(), events: [progress(3, 3), done()] }, "synced", "Synced"],
    ["syncing: progress 12/55", { gh: okGh(), events: [progress(12, 55)] }, "syncing", "Syncing 12/55"],
    ["syncing: progress after an earlier done", { gh: okGh(), events: [done(), progress(1, 4)] }, "syncing", "Syncing 1/4"],
    [
      "offline: cached time is latest success",
      { gh: okGh(), online: false, scopes: [scope("2026-11-18T13:40:00Z"), scope("2026-11-18T14:02:00Z")] },
      "offline",
      "Offline (cached 14:02)",
    ],
    [
      "offline: gh Network error",
      { gh: { error: "Network" }, scopes: [scope("2026-11-18T14:02:00Z")] },
      "offline",
      "Offline (cached 14:02)",
    ],
    ["offline: no cache known", { gh: okGh(), online: false }, "offline", "Offline"],
    [
      "offline: done event newer than rows",
      { gh: okGh(), online: false, scopes: [scope("2026-11-18T14:02:00Z")], events: [done(true, null, "2026-11-18T14:20:00Z")] },
      "offline",
      "Offline (cached 14:20)",
    ],
    ["rate-limited: exhausted sample", { gh: exhausted(14, 52) }, "rate-limited", "Rate-limited (resets 14:52)"],
    ["rate-limited: gh RateLimited code", { gh: { error: "RateLimited" } }, "rate-limited", "Rate-limited"],
    ["rate-limited: sync run error", { gh: okGh({ rate_limits: [] }), events: [done(false, "RateLimited")] }, "rate-limited", "Rate-limited"],
    ["rate-limited: scope error", { gh: okGh({ rate_limits: [] }), scopes: [scope(null, { Code: "RateLimited" })] }, "rate-limited", "Rate-limited"],
    ["unauth: gh authenticated=false", { gh: okGh({ authenticated: false }) }, "unauthenticated", "gh not authenticated"],
    ["unauth: gh not installed", { gh: okGh({ installed: false }) }, "unauthenticated", "gh not authenticated"],
    ["unauth: NotAuthenticated code", { gh: { error: "NotAuthenticated" } }, "unauthenticated", "gh not authenticated"],
    ["unauth: GhMissing code", { gh: { error: "GhMissing" } }, "unauthenticated", "gh not authenticated"],
    ["unauth: sync says NotAuthenticated", { gh: null, events: [done(false, "NotAuthenticated")] }, "unauthenticated", "gh not authenticated"],
  ];
  it.each(table)("%s", (_name, input, kind, label) => {
    const p = run(input);
    expect(p.kind).toBe(kind);
    expect(p.label).toBe(label);
  });

  it("each state has its own tone and glyph (never colour-only)", () => {
    const pills = [
      run({ gh: okGh() }),
      run({ gh: okGh(), events: [progress(1, 2)] }),
      run({ gh: okGh(), online: false }),
      run({ gh: exhausted(14, 52) }),
      run({ gh: { error: "NotAuthenticated" } }),
    ];
    expect(pills.map((p) => p.kind)).toEqual(["synced", "syncing", "offline", "rate-limited", "unauthenticated"]);
    expect(new Set(pills.map((p) => p.tone)).size).toBe(5);
    expect(new Set(pills.map((p) => p.icon)).size).toBe(5);
  });
});

// --- U3 clause 2 (#40): boundaries ---
describe("U3 clause 2 (#40): boundaries", () => {
  it("remaining 1 is not rate-limited; remaining 0 is", () => {
    const one = okGh({ rate_limits: [{ resource: "core", remaining: 1, limit: 5000, reset: secs(14, 52) }] });
    expect(run({ gh: one }).kind).toBe("synced");
    expect(run({ gh: exhausted(14, 52) }).kind).toBe("rate-limited");
  });

  it("an exhausted window whose reset has passed (or is now) is not rate-limited", () => {
    expect(run({ gh: exhausted(14, 30) }).kind).toBe("synced"); // reset == now
    expect(run({ gh: exhausted(14, 0) }).kind).toBe("synced");
    expect(run({ gh: exhausted(14, 31) }).label).toBe("Rate-limited (resets 14:31)");
  });

  it("several exhausted buckets show the latest reset", () => {
    const gh = okGh({
      rate_limits: [
        { resource: "core", remaining: 0, limit: 5000, reset: secs(14, 40) },
        { resource: "graphql", remaining: 0, limit: 5000, reset: secs(15, 5) },
        { resource: "search", remaining: 5, limit: 30, reset: secs(16, 0) },
      ],
    });
    expect(run({ gh }).label).toBe("Rate-limited (resets 15:05)");
  });

  it("syncing 0/N and N/N", () => {
    expect(run({ events: [progress(0, 5)] }).label).toBe("Syncing 0/5");
    expect(run({ events: [progress(5, 5)] }).label).toBe("Syncing 5/5");
  });

  it("online undefined counts as online", () => {
    expect(statusPill({ gh: okGh(), now: NOW }).kind).toBe("synced");
  });

  it("default formatter is local hh:mm", () => {
    const ms = Date.UTC(2026, 10, 18, 9, 5);
    const d = new Date(ms);
    const want = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    expect(localHhMm(ms)).toBe(want);
    expect(statusPill({ gh: okGh(), online: false, scopes: [scope(new Date(ms).toISOString())] }).label).toBe(
      `Offline (cached ${want})`,
    );
  });
});

// --- U3 clause 2 (#40): priority conflicts ---
describe("U3 clause 2 (#40): priority order from DESIGN.md Status states", () => {
  it("documents the order, most blocking first", () => {
    // #53 adds "stalled" between offline and syncing (it replaces Syncing).
    // #51 adds "unavailable": the pill logic itself failed.
    expect(PILL_PRIORITY).toEqual(["unavailable", "unauthenticated", "rate-limited", "offline", "stalled", "syncing", "synced"]);
  });

  const conflicts: Array<[string, PillInput, string]> = [
    ["unauth beats rate-limit", { gh: { error: "NotAuthenticated" }, events: [done(false, "RateLimited")] }, "unauthenticated"],
    ["unauth beats offline", { gh: okGh({ authenticated: false }), online: false }, "unauthenticated"],
    ["unauth beats syncing", { gh: okGh({ authenticated: false }), events: [progress(1, 3)] }, "unauthenticated"],
    ["rate-limit beats offline", { gh: exhausted(14, 52), online: false }, "rate-limited"],
    ["rate-limit beats syncing", { gh: exhausted(14, 52), events: [progress(1, 3)] }, "rate-limited"],
    ["offline beats syncing", { gh: okGh(), online: false, events: [progress(1, 3)] }, "offline"],
    ["syncing beats synced", { gh: okGh(), scopes: [scope("2026-11-18T14:02:00Z")], events: [progress(1, 3)] }, "syncing"],
    [
      "all at once: unauth wins",
      { gh: okGh({ authenticated: false, rate_limits: [{ remaining: 0, limit: 1, reset: secs(15, 0) }] }), online: false, events: [progress(1, 3)] },
      "unauthenticated",
    ],
    [
      "a successful gh check overrides a stale sync auth error",
      { gh: okGh(), scopes: [scope(null, { Code: "NotAuthenticated" })] },
      "synced",
    ],
  ];
  it.each(conflicts)("%s", (_n, input, kind) => {
    expect(run(input).kind).toBe(kind);
  });
});

// --- U3 clause 2 (#40): hostile inputs degrade safely ---
describe("U3 clause 2 (#40): hostile inputs never throw and never leak backend text", () => {
  const hostile: Array<[string, unknown, string, string]> = [
    ["null input", null, "synced", "Synced"],
    ["undefined input", undefined, "synced", "Synced"],
    ["empty object", {}, "synced", "Synced"],
    ["gh null fields", { gh: { ok: { installed: null, authenticated: null, rate_limits: null } } }, "synced", "Synced"],
    ["gh ok not an object", { gh: { ok: "yes" } }, "synced", "Synced"],
    ["scopes not an array", { scopes: "nope" }, "synced", "Synced"],
    ["scopes with null rows", { scopes: [null, undefined, 3] }, "synced", "Synced"],
    ["events not an array", { events: { type: "progress" } }, "synced", "Synced"],
    ["event without payload", { events: [{ type: "progress" }] }, "synced", "Synced"],
    ["unknown event type", { events: [{ type: "boom", payload: {} }] }, "synced", "Synced"],
    ["NaN counts", { events: [progress(NaN, NaN)] }, "syncing", "Syncing"],
    ["NaN done, valid total", { events: [progress(NaN, 4)] }, "syncing", "Syncing 0/4"],
    ["n > N clamps", { events: [progress(9, 4)] }, "syncing", "Syncing 4/4"],
    ["negative n", { events: [progress(-3, 4)] }, "syncing", "Syncing 0/4"],
    ["negative N", { events: [progress(1, -4)] }, "syncing", "Syncing"],
    ["zero N", { events: [progress(0, 0)] }, "syncing", "Syncing"],
    ["Infinity N", { events: [progress(1, Infinity)] }, "syncing", "Syncing"],
    ["huge N", { events: [progress(1, 1e308)] }, "syncing", "Syncing"],
    ["fractional counts floor", { events: [progress(2.7, 4.9)] }, "syncing", "Syncing 2/4"],
    ["string counts", { events: [progress("3", "5")] }, "syncing", "Syncing"],
    [
      "huge reset timestamp",
      { gh: okGh({ rate_limits: [{ remaining: 0, limit: 5000, reset: 1e300 }] }) },
      "rate-limited",
      "Rate-limited",
    ],
    [
      "NaN reset",
      { gh: okGh({ rate_limits: [{ remaining: 0, limit: 5000, reset: NaN }] }) },
      "rate-limited",
      "Rate-limited",
    ],
    [
      "NaN remaining ignored",
      { gh: okGh({ rate_limits: [{ remaining: NaN, limit: 5000, reset: secs(15, 0) }] }) },
      "synced",
      "Synced",
    ],
    ["negative remaining is exhausted", { gh: okGh({ rate_limits: [{ remaining: -1, reset: secs(15, 0) }] }) }, "rate-limited", "Rate-limited (resets 15:00)"],
    ["huge last_success", { online: false, scopes: [scope("+275760-09-13T00:00:01Z")] }, "offline", "Offline"],
    ["garbage last_success", { online: false, scopes: [scope("yesterday-ish")] }, "offline", "Offline"],
    ["numeric last_success", { online: false, scopes: [{ last_success: 12345 }] }, "offline", "Offline"],
    ["unknown gh error code", { gh: { error: "Kaboom" } }, "synced", "Synced"],
    ["raw gh error text", { gh: { error: "fatal: <script>alert(1)</script> token ghp_abc" } }, "synced", "Synced"],
    ["unknown stored error", { scopes: [scope(null, "Unknown")] }, "synced", "Synced"],
    ["unknown Code value", { scopes: [scope(null, { Code: "SecretLeak ghp_123" })] }, "synced", "Synced"],
    ["error object with message", { gh: { error: { message: "NotAuthenticated" } } }, "synced", "Synced"],
  ];
  it.each(hostile)("%s", (_n, input, kind, label) => {
    let p: ReturnType<typeof statusPill> | undefined;
    expect(() => (p = statusPill({ now: NOW, formatTime: utc, ...(input as object) }))).not.toThrow();
    expect(statusPill(input as PillInput)).toBeTruthy();
    expect(p!.kind).toBe(kind);
    expect(p!.label).toBe(label);
  });

  it("a throwing or lying formatter degrades to a label without a time", () => {
    const boom = () => {
      throw new Error("tz");
    };
    expect(run({ gh: exhausted(14, 52), formatTime: boom }).label).toBe("Rate-limited");
    expect(run({ gh: exhausted(14, 52), formatTime: () => "<b>x</b>" }).label).toBe("Rate-limited");
  });

  it("a getter that throws inside the input still yields a safe pill", () => {
    const evil = {
      get gh(): never {
        throw new Error("boom");
      },
    };
    expect(statusPill(evil as unknown as PillInput)).toEqual({
      kind: "unavailable",
      label: "Sync status unavailable",
      tone: "attn",
      icon: "warn",
    });
  });

  it("labels only ever use fixed words, digits and times", () => {
    const leaks = ["fatal", "<script>", "ghp_", "Kaboom", "SecretLeak", "acme"];
    for (const [, input] of hostile) {
      const label = statusPill({ now: NOW, formatTime: utc, ...(input as object) }).label;
      expect(label).toMatch(/^(Synced|Syncing( \d+\/\d+)?|Offline( \(cached \d\d:\d\d\))?|Rate-limited( \(resets \d\d:\d\d\))?|gh not authenticated|Sync status unavailable)$/);
      for (const l of leaks) expect(label).not.toContain(l);
    }
  });
});

// --- U19 clause 1 (#57): Detail and Sweep batches get their own pill label, never an org count ---
describe("U19 clause 1 (#57): the pill labels Detail and Sweep batches apart from orgs", () => {
  const phased = (phase: unknown, done: unknown, total: unknown): SyncEventIn => ({
    type: "progress",
    payload: { phase, org: "", done, total, prs: 10, failed: 0, error: null },
  });
  const disc = (done: number, total: number): SyncEventIn => ({
    type: "progress",
    payload: { phase: "Discovery", org: "acme", done, total, prs: 3, failed: 0, error: null },
  });
  const ORG_COUNT = /^Syncing \d+\/\d+$/;

  it("clause 1: during Detail the pill counts PR-detail batches under its own label", () => {
    const p = run({ gh: okGh(), events: [disc(1, 2), disc(2, 2), phased("Detail", 3, 7)] });
    expect(p).toMatchObject({ kind: "syncing", label: "Syncing PR details 3/7" });
    expect(p.label).not.toMatch(ORG_COUNT);
  });

  it("clause 1: Detail batches are never shown as an org count (start, end, clamp, bad total)", () => {
    const cases: Array<[SyncEventIn, string]> = [
      [phased("Detail", 0, 5), "Syncing PR details 0/5"],
      [phased("Detail", 5, 5), "Syncing PR details 5/5"],
      [phased("Detail", 9, 5), "Syncing PR details 5/5"],
      [phased("Detail", 1, 0), "Syncing PR details"],
      [phased("Detail", 1, NaN), "Syncing PR details"],
    ];
    for (const [ev, label] of cases) {
      const p = run({ gh: okGh(), events: [ev] });
      expect(p.label).toBe(label);
      expect(p.label).not.toMatch(ORG_COUNT);
    }
  });

  it("clause 1: during the Sweep the pill has its own label, never an org count", () => {
    const p = run({ gh: okGh(), events: [disc(2, 2), phased("Detail", 4, 4), phased("Sweep", 1, 3)] });
    expect(p).toMatchObject({ kind: "syncing", label: "Checking closed PRs 1/3" });
    expect(p.label).not.toMatch(ORG_COUNT);
    expect(run({ events: [phased("Sweep", 1, -1)] }).label).toBe("Checking closed PRs");
  });

  it("clause 1: Discovery and phase-less progress still count orgs exactly as before", () => {
    expect(run({ gh: okGh(), events: [disc(1, 4)] }).label).toBe("Syncing 1/4");
    expect(run({ gh: okGh(), events: [progress(1, 4)] }).label).toBe("Syncing 1/4");
    expect(run({ gh: okGh(), events: [phased(null, 1, 4)] }).label).toBe("Syncing 1/4");
  });

  it("clause 1: an unknown phase shows plain Syncing without any count", () => {
    for (const ph of ["Mystery", 3, { Detail: true }, "<b>x</b>"]) {
      expect(run({ gh: okGh(), events: [phased(ph, 2, 5)] }).label).toBe("Syncing");
    }
  });

  it("clause 1: a done after Detail or Sweep returns the pill to Synced; priority still wins", () => {
    expect(run({ gh: okGh(), events: [phased("Detail", 1, 2), done()] }).label).toBe("Synced");
    expect(run({ gh: okGh(), online: false, events: [phased("Sweep", 1, 2)] }).kind).toBe("offline");
  });
});

// Missed-done harness (#53): feeds the pill's events and the run reducer
// exactly as App.svelte does, with every time given by the test (fake time).
function liveRun(staleMs?: number) {
  let events: SyncEventIn[] = [];
  let state: SyncRunState = initialSyncRun;
  return {
    event(e: SyncEventIn, at: number) {
      events = [...events, e];
      state = syncRunReducer(state, { type: e.type, payload: e.payload, at });
    },
    tick(at: number) {
      state = syncRunReducer(state, { type: "tick", at, ...(staleMs === undefined ? {} : { staleMs }) });
    },
    pill: (over: PillInput = {}) => run({ gh: okGh(), events, run: state, ...over }),
    get state() {
      return state;
    },
  };
}
const T0 = Date.UTC(2026, 10, 18, 14, 0);

// --- U19 clause 1 (#53): no sync event for the staleness period leaves Syncing ---
describe("U19 clause 1 (#53): a missed done event stalls the pill", () => {
  it("clause 1: Syncing until the staleness period passes, then Sync stalled with the last update time", () => {
    const r = liveRun(60_000);
    r.event(progress(1, 3), T0);
    r.tick(T0 + 30_000);
    expect(r.pill()).toMatchObject({ kind: "syncing", label: "Syncing 1/3" });
    r.tick(T0 + 59_999);
    expect(r.pill()).toMatchObject({ kind: "syncing", label: "Syncing 1/3" });
    r.tick(T0 + 60_000);
    expect(r.pill()).toEqual({ kind: "stalled", label: "Sync stalled (last update 14:00)", tone: "wait", icon: "sync" });
  });

  it("clause 1: with the default staleness period the pill stalls at DEFAULT_STALE_MS, not before", () => {
    const r = liveRun();
    r.event(progress(2, 5), T0);
    r.tick(T0 + DEFAULT_STALE_MS - 1);
    expect(r.pill().kind).toBe("syncing");
    r.tick(T0 + DEFAULT_STALE_MS);
    expect(r.pill().label).toBe("Sync stalled (last update 14:00)");
  });

  it("clause 1: a stalled pill without a usable time says just Sync stalled; blocking states still win", () => {
    expect(run({ run: { phase: "stalled", lastEventAt: NaN } }).label).toBe("Sync stalled");
    expect(run({ run: { phase: "stalled", lastEventAt: T0 }, formatTime: () => "soon" }).label).toBe("Sync stalled");
    const stalled = { phase: "stalled", lastEventAt: T0 };
    expect(run({ gh: okGh(), online: false, run: stalled }).kind).toBe("offline");
    expect(run({ gh: { error: "NotAuthenticated" }, run: stalled }).kind).toBe("unauthenticated");
    expect(run({ gh: exhausted(14, 52), run: stalled }).kind).toBe("rate-limited");
  });
});

// --- U19 clause 2 (#53): staleness period and clock are injected (no real time) ---
describe("U19 clause 2 (#53): staleness period and clock are injected", () => {
  afterEach(() => vi.restoreAllMocks());

  it("clause 2: the injected staleness period decides, read from the tick's clock, never Date.now", () => {
    const realNow = vi.spyOn(Date, "now").mockReturnValue(T0 + 365 * 86_400_000);
    const short = liveRun(1_000);
    short.event(progress(1, 3), T0);
    short.tick(T0 + 999);
    expect(short.pill().kind).toBe("syncing");
    short.tick(T0 + 1_000);
    expect(short.pill().kind).toBe("stalled");
    const long = liveRun(10 * 60_000);
    long.event(progress(1, 3), T0);
    long.tick(T0 + DEFAULT_STALE_MS);
    expect(long.pill().kind).toBe("syncing");
    long.tick(T0 + 10 * 60_000);
    expect(long.pill().kind).toBe("stalled");
    expect(realNow).not.toHaveBeenCalled();
  });

  it("clause 2: the pill's own now never stalls a run the injected clock says is live", () => {
    const r = liveRun(60_000);
    r.event(progress(1, 3), T0);
    r.tick(T0 + 1_000);
    expect(r.pill({ now: T0 + 1e9 }).label).toBe("Syncing 1/3");
  });
});

// --- U19 clause 3 (#53): a later event restores the normal pill ---
describe("U19 clause 3 (#53): a later event restores the normal pill state", () => {
  const stalledRun = () => {
    const r = liveRun(60_000);
    r.event(progress(1, 3), T0);
    r.tick(T0 + 60_000);
    expect(r.pill().kind).toBe("stalled");
    return r;
  };

  it("clause 3: a later progress event shows Syncing n/N again", () => {
    const r = stalledRun();
    r.event(progress(2, 3), T0 + 61_000);
    expect(r.pill()).toMatchObject({ kind: "syncing", label: "Syncing 2/3" });
  });

  it("clause 3: a later progress refreshes staleness: no stall until a full period after it", () => {
    const r = stalledRun();
    r.event(progress(2, 3), T0 + 61_000);
    r.tick(T0 + 61_000 + 59_999);
    expect(r.pill().kind).toBe("syncing");
    r.tick(T0 + 61_000 + 60_000);
    expect(r.pill()).toMatchObject({ kind: "stalled", label: "Sync stalled (last update 14:01)" });
  });

  it("clause 3: a later done event shows Synced and later ticks keep it", () => {
    const r = stalledRun();
    r.event(done(), T0 + 61_000);
    expect(r.pill()).toMatchObject({ kind: "synced", label: "Synced" });
    r.tick(T0 + 1e9);
    expect(r.pill().kind).toBe("synced");
  });
});

// --- U19 (#51): a failing pill shows an explicit attention state, never Synced ---
describe("U19 clause 3 (#51): the pill's own failure is never shown as Synced", () => {
  const throwing = (field: string): PillInput =>
    Object.defineProperty({}, field, {
      enumerable: true,
      get() {
        throw new Error("boom");
      },
    }) as PillInput;

  it.each(["gh", "scopes", "events", "online", "run", "now", "formatTime"])(
    "a throwing %s getter yields the attention pill",
    (field) => {
      const p = statusPill(throwing(field));
      expect(p.kind).toBe("unavailable");
      expect(p.label).toBe("Sync status unavailable");
      expect(p.tone).toBe("attn");
      expect(p.label).not.toMatch(/Synced/);
    },
  );

  it("a throwing input that otherwise looks healthy still never reads Synced", () => {
    const input = {
      gh: okGh(),
      scopes: [scope("2026-11-18T14:02:00Z")],
      get events(): never {
        throw new Error("boom");
      },
    };
    const p = statusPill(input as unknown as PillInput);
    expect(p.kind).not.toBe("synced");
    expect(p.label).not.toBe("Synced");
    expect(p.tone).not.toBe("neutral");
  });

  it("a scope list whose iteration throws yields the attention pill", () => {
    const scopes = [scope(null)];
    Object.defineProperty(scopes, "filter", {
      value: () => {
        throw new Error("boom");
      },
    });
    expect(statusPill({ gh: okGh(), scopes }).kind).toBe("unavailable");
  });

  it("each call returns a fresh pill (the fallback cannot be mutated into Synced)", () => {
    const a = statusPill(throwing("gh"));
    (a as { label: string }).label = "Synced";
    expect(statusPill(throwing("gh")).label).toBe("Sync status unavailable");
  });
});
