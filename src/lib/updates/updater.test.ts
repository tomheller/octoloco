import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { get } from "svelte/store";
import { createUpdater, DAY_MS, releaseUrl, type UpdateInfo, type UpdaterApi } from "./updater";

const info: UpdateInfo = { version: "0.3.0", current: "0.2.0", notes: "## v0.3.0\n- a" };

function double(over: Partial<UpdaterApi> = {}): UpdaterApi & { check: ReturnType<typeof vi.fn>; install: ReturnType<typeof vi.fn>; restart: ReturnType<typeof vi.fn> } {
  return {
    check: vi.fn(async () => ({ ok: null })),
    install: vi.fn(async () => ({ ok: null as null })),
    restart: vi.fn(async () => {}),
    getChecks: vi.fn(async () => true),
    setChecks: vi.fn(async () => ({ ok: null as null })),
    version: vi.fn(async () => "0.2.0"),
    ...over,
  } as never;
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("schedule", () => {
  it("checks shortly after start, then daily", async () => {
    const api = double();
    const u = createUpdater(api, { startDelayMs: 1000 });
    u.start();
    expect(api.check).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1000);
    expect(api.check).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(DAY_MS - 1);
    expect(api.check).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(api.check).toHaveBeenCalledTimes(2);
    u.stop();
  });

  it("does nothing when automatic checks are off", async () => {
    const api = double({ getChecks: vi.fn(async () => false) });
    const u = createUpdater(api, { startDelayMs: 10 });
    u.start();
    await vi.advanceTimersByTimeAsync(10);
    expect(api.check).not.toHaveBeenCalled();
    u.stop();
  });

  it("waits while busy and checks once the app is quiet", async () => {
    let busy = true;
    const api = double();
    const u = createUpdater(api, { startDelayMs: 10, busyRetryMs: 100, isBusy: () => busy });
    u.start();
    await vi.advanceTimersByTimeAsync(10);
    await vi.advanceTimersByTimeAsync(250);
    expect(api.check).not.toHaveBeenCalled();
    busy = false;
    await vi.advanceTimersByTimeAsync(100);
    expect(api.check).toHaveBeenCalledTimes(1);
    u.stop();
  });

  it("stop cancels the schedule", async () => {
    const api = double();
    const u = createUpdater(api, { startDelayMs: 10 });
    u.start();
    u.stop();
    await vi.advanceTimersByTimeAsync(DAY_MS);
    expect(api.check).not.toHaveBeenCalled();
  });

  it("does not re-check while an update already waits", async () => {
    const api = double({ check: vi.fn(async () => ({ ok: info })) });
    const u = createUpdater(api, { startDelayMs: 10, everyMs: 100 });
    u.start();
    await vi.advanceTimersByTimeAsync(10);
    expect(get(u.state).kind).toBe("available");
    await vi.advanceTimersByTimeAsync(500);
    expect(api.check).toHaveBeenCalledTimes(1);
    u.stop();
  });
});

describe("checking", () => {
  it("an automatic failure stays quiet; a manual one is reported", async () => {
    const api = double({ check: vi.fn(async () => ({ err: "Unavailable" as const })) });
    const u = createUpdater(api, { startDelayMs: 10, now: () => 42 });
    u.start();
    await vi.advanceTimersByTimeAsync(10);
    expect(get(u.state).kind).toBe("idle");
    expect(get(u.manualResult)).toBe("none");
    expect(get(u.lastChecked)).toBe(42);
    await u.checkNow();
    expect(get(u.manualResult)).toBe("failed");
    u.stop();
  });

  it("a manual check reports up to date or found", async () => {
    const api = double();
    const u = createUpdater(api);
    await u.checkNow();
    expect(get(u.manualResult)).toBe("current");
    api.check.mockResolvedValue({ ok: info });
    await u.checkNow();
    expect(get(u.manualResult)).toBe("found");
    expect(get(u.state)).toEqual({ kind: "available", info });
  });

  it("a thrown check counts as a failed one", async () => {
    const u = createUpdater(double({ check: vi.fn(async () => { throw new Error("x"); }) }));
    await u.checkNow();
    expect(get(u.manualResult)).toBe("failed");
    expect(get(u.state).kind).toBe("idle");
  });
});

describe("installing", () => {
  async function found() {
    const api = double({ check: vi.fn(async () => ({ ok: info })) });
    const u = createUpdater(api);
    await u.checkNow();
    return { api, u };
  }

  it("downloads only when asked, then waits for a restart", async () => {
    const { api, u } = await found();
    expect(api.install).not.toHaveBeenCalled();
    await u.install();
    expect(get(u.state)).toEqual({ kind: "ready", info });
    expect(api.restart).not.toHaveBeenCalled();
    await u.restart();
    expect(api.restart).toHaveBeenCalledTimes(1);
  });

  it("restart does nothing before an install", async () => {
    const { api, u } = await found();
    await u.restart();
    expect(api.restart).not.toHaveBeenCalled();
  });

  it("a failed install can be retried", async () => {
    const { api, u } = await found();
    api.install.mockResolvedValueOnce({ err: "Install" });
    await u.install();
    expect(get(u.state)).toEqual({ kind: "failed", info, code: "Install" });
    await u.install();
    expect(get(u.state).kind).toBe("ready");
  });

  it("dismissing hides the banner for that version only", async () => {
    const { u } = await found();
    u.dismiss();
    expect(get(u.dismissed)).toBe("0.3.0");
  });
});

describe("releaseUrl", () => {
  it("points at the tag's release page", () => {
    expect(releaseUrl("0.3.0")).toBe("https://github.com/tomheller/octoloco/releases/tag/v0.3.0");
  });
});
