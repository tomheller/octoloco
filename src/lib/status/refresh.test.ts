// U17 / S8 (#41): refresh outcomes are messages, not errors.
import { describe, expect, it } from "vitest";
import { refreshMessage } from "./refresh";

// --- U17 clause 2 (#41): every TriggerOutcome is a plain message ---
describe("U17 clause 2 (#41): refreshMessage", () => {
  const table: Array<[string, string, string]> = [
    ["Started", "Sync started.", "needs"],
    ["AlreadyRunning", "A sync is already running; it will finish on its own.", "neutral"],
    ["Paused", "Sync is paused: the rate limit is nearly used up. It resumes after the reset.", "wait"],
    ["NotDue", "Not due yet: the last sync was moments ago.", "neutral"],
    ["Unavailable", "Sync is unavailable: the local database could not be opened.", "wait"],
  ];
  it.each(table)("%s", (outcome, text, tone) => {
    const m = refreshMessage({ ok: outcome });
    expect(m).toEqual({ outcome, text, tone, isError: false });
  });

  it("AlreadyRunning and Paused are never errors and never use the failure tone", () => {
    for (const o of ["AlreadyRunning", "Paused"]) {
      const m = refreshMessage({ ok: o });
      expect(m.isError).toBe(false);
      expect(m.tone).not.toBe("fail");
    }
  });

  it.each([
    ["a failed call", { error: "Unknown" }],
    ["an unknown outcome", { ok: "Exploded" }],
    ["a prototype key", { ok: "toString" }],
    ["raw text", { error: "panic at src/sync.rs:42 token ghp_x" }],
    ["null", null],
    ["a string", "Started"],
  ])("%s is the only error, shown without backend text", (_n, r) => {
    const m = refreshMessage(r);
    expect(m).toEqual({ outcome: "Failed", text: "Refresh failed (Unknown).", tone: "fail", isError: true });
  });
});
