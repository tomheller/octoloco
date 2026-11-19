// U3 / U19 (#40): the title-bar pill comes from one pure function.
import { describe, expect, it } from "vitest";
import { PILL_PRIORITY, localHhMm, statusPill, type PillInput, type SyncEventIn } from "./pill";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
const NOW = Date.UTC(2026, 10, 18, 14, 30);
const secs = (h: number, m: number) => Date.UTC(2026, 10, 18, h, m) / 1000;

const okGh = (over: Record<string, unknown> = {}) => ({
  ok: {
    installed: true,
    authenticated: true,
    user: "tomh",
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
    expect(PILL_PRIORITY).toEqual(["unauthenticated", "rate-limited", "offline", "syncing", "synced"]);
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
    expect(statusPill(evil as unknown as PillInput)).toEqual({ kind: "synced", label: "Synced", tone: "neutral", icon: "cc" });
  });

  it("labels only ever use fixed words, digits and times", () => {
    const leaks = ["fatal", "<script>", "ghp_", "Kaboom", "SecretLeak", "acme"];
    for (const [, input] of hostile) {
      const label = statusPill({ now: NOW, formatTime: utc, ...(input as object) }).label;
      expect(label).toMatch(/^(Synced|Syncing( \d+\/\d+)?|Offline( \(cached \d\d:\d\d\))?|Rate-limited( \(resets \d\d:\d\d\))?|gh not authenticated)$/);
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
