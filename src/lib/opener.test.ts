// U12 (item 118): openExternal goes through the opener plugin's open_url
// command, refuses non-web URLs without a call, and reports failure as false.
import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: unknown[][] = [];
let fail = false;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (...a: unknown[]) => {
    calls.push(a);
    if (fail) throw new Error("denied");
  },
}));

const { openExternal } = await import("./opener");

describe("U12 (item 118): openExternal uses the opener plugin", () => {
  beforeEach(() => {
    calls.length = 0;
    fail = false;
  });

  it("calls plugin:opener|open_url with the URL", async () => {
    expect(await openExternal("https://github.com/acme/api/pull/42")).toBe(true);
    expect(calls).toEqual([["plugin:opener|open_url", { url: "https://github.com/acme/api/pull/42" }]]);
  });

  it("refuses a non-web URL without calling", async () => {
    expect(await openExternal("javascript:alert(1)")).toBe(false);
    expect(calls).toEqual([]);
  });

  it("a failing call is false, never a throw", async () => {
    fail = true;
    expect(await openExternal("https://github.com/x")).toBe(false);
    expect(calls).toHaveLength(1);
  });
});
