// U17 / U19 (#41): gh panel view model from check_gh.
import { describe, expect, it } from "vitest";
import { ghPanel, type GhPanelInput } from "./ghPanel";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
const secs = (h: number, m: number) => Date.UTC(2026, 10, 18, h, m) / 1000;

const status = (over: Record<string, unknown> = {}) => ({
  ok: {
    installed: true,
    authenticated: true,
    user: "tosca",
    scopes: ["repo", "read:org", "gist"],
    has_read_org: true,
    rate_limits: [
      { resource: "core", remaining: 4812, limit: 5000, reset: secs(14, 52) },
      { resource: "graphql", remaining: 0, limit: 5000, reset: secs(15, 5) },
    ],
    ...over,
  },
});
const run = (i: GhPanelInput) => ghPanel({ phase: "done", formatTime: utc, ...i });

// --- U17 clause 1 (#41): installed, authenticated, user, scopes, rate limits ---
describe("U17 clause 1 (#41): the gh panel shows every gh fact", () => {
  it("ok status lists installed, authenticated, user, scopes and per-resource limits", () => {
    const p = run({ result: status() });
    expect(p.state).toBe("ok");
    expect(p.title).toBe("Authenticated as tosca");
    expect(p.installed).toBe(true);
    expect(p.authenticated).toBe(true);
    expect(p.user).toBe("tosca");
    expect(p.scopes).toEqual(["repo", "read:org", "gist"]);
    expect(p.missingScopes).toEqual([]);
    expect(p.limits).toEqual([
      { resource: "core", limit: 5000, remaining: 4812, used: 188, resets: "14:52", exhausted: false },
      { resource: "graphql", limit: 5000, remaining: 0, used: 5000, resets: "15:05", exhausted: true },
    ]);
  });
});

// --- U17 clause 1 (#41): distinct states for missing gh, no auth, missing read:org ---
describe("U17 clause 1 (#41): distinct panel states", () => {
  const table: Array<[string, GhPanelInput, string, string]> = [
    ["never checked", { phase: "idle", result: null }, "no-data", "No gh data yet"],
    ["loading", { phase: "loading", result: null }, "loading", "Checking gh…"],
    ["gh missing (code)", { result: { error: "GhMissing" } }, "missing", "gh is not installed"],
    ["gh missing (status)", { result: status({ installed: false, authenticated: false }) }, "missing", "gh is not installed"],
    ["not authenticated (code)", { result: { error: "NotAuthenticated" } }, "unauthenticated", "gh is not signed in"],
    ["not authenticated (status)", { result: status({ authenticated: false }) }, "unauthenticated", "gh is not signed in"],
    ["missing read:org", { result: status({ scopes: ["repo"], has_read_org: false }) }, "missing-scope", "Missing scope: read:org"],
    ["missing repo", { result: status({ scopes: ["read:org"] }) }, "missing-scope", "Missing scope: repo"],
    ["missing both", { result: status({ scopes: [], has_read_org: false }) }, "missing-scope", "Missing scope: repo, read:org"],
    ["failed: Network", { result: { error: "Network" } }, "failed", "Couldn't check gh"],
    ["failed: RateLimited", { result: { error: "RateLimited" } }, "failed", "Couldn't check gh"],
    ["failed: Unknown", { result: { error: "Unknown" } }, "failed", "Couldn't check gh"],
    ["loading with an old result keeps the result", { phase: "loading", result: status() }, "ok", "Authenticated as tosca"],
  ];
  it.each(table)("%s", (_n, input, state, title) => {
    const p = run(input);
    expect(p.state).toBe(state);
    expect(p.title).toBe(title);
  });

  it("read:org follows the backend's has_read_org, not the raw scope list (K5 decided in Rust)", () => {
    expect(run({ result: status({ scopes: ["repo", "read:org"], has_read_org: false }) }).missingScopes).toEqual(["read:org"]);
  });

  it("missing gh outranks no auth, which outranks missing scopes", () => {
    expect(run({ result: status({ installed: false, authenticated: false, scopes: [], has_read_org: false }) }).state).toBe("missing");
    expect(run({ result: status({ authenticated: false, scopes: [], has_read_org: false }) }).state).toBe("unauthenticated");
  });

  it("the failed state carries the typed code only", () => {
    expect(run({ result: { error: "Network" } }).failure).toBe("Network");
    expect(run({ result: { error: "stderr: token ghp_SECRET expired" } }).failure).toBe("Unknown");
  });
});

// --- U17 clause 1 (#41): hostile inputs ---
describe("U17 clause 1 (#41): hostile inputs never throw or leak", () => {
  const hostile: Array<[string, unknown, string]> = [
    ["null", null, "no-data"],
    ["undefined", undefined, "no-data"],
    ["ok is a string", { result: { ok: "yes" } }, "failed"],
    ["null fields", { result: { ok: { installed: null, authenticated: null, scopes: null, rate_limits: null } } }, "missing"],
    ["error object", { result: { error: { message: "boom" } } }, "failed"],
  ];
  it.each(hostile)("%s", (_n, input, state) => {
    expect(() => ghPanel(input as GhPanelInput)).not.toThrow();
    expect(ghPanel({ formatTime: utc, ...(input as object) }).state).toBe(state);
  });

  it("bad rate samples are dropped or clamped", () => {
    const p = run({
      result: status({
        rate_limits: [
          null,
          { resource: "core", remaining: NaN, limit: 5000, reset: 1 },
          { resource: "graphql", remaining: 10, limit: 0, reset: 1 },
          { resource: "search", remaining: 99, limit: 30, reset: 1e300 },
          { resource: "<img onerror=x>", remaining: -5, limit: 10, reset: secs(14, 0) },
          { resource: "huge", remaining: 1, limit: 1e300, reset: 1 },
        ],
      }),
    });
    expect(p.limits).toEqual([
      { resource: "search", limit: 30, remaining: 30, used: 0, resets: null, exhausted: false },
      { resource: "other", limit: 10, remaining: 0, used: 10, resets: "14:00", exhausted: true },
    ]);
  });

  it("odd user and scope strings are not shown", () => {
    const p = run({ result: status({ user: "<script>x</script>", scopes: ["repo", "read:org", "Robert'); DROP", 7] }) });
    expect(p.user).toBeNull();
    expect(p.title).toBe("Authenticated");
    expect(p.scopes).toEqual(["repo", "read:org"]);
  });

  it("a throwing getter yields the no-data state", () => {
    const evil = {
      get result(): never {
        throw new Error("x");
      },
    };
    expect(ghPanel(evil as unknown as GhPanelInput).state).toBe("no-data");
  });
});
