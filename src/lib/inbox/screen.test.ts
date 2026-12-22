// U1 (#73): the inbox loader / store and the row meta formatters, pure.
import { describe, expect, it } from "vitest";
import type { InboxError } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { inboxRow } from "./fixtures";
import { ciGlyph, diffParts, formatAge, reviewGlyph } from "./rowMeta";
import { applyLoad, createInboxScreen, inboxErrorMessage, INBOX_ERROR_MESSAGES, INITIAL_INBOX_STATE, loadInbox } from "./screen";

const TALLY = { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 };

function api() {
  const m = mockApi();
  m.inbox = { rows: { NeedsMe: [inboxRow({ node_id: "PR_1" })] }, tally: { ...TALLY } };
  return m;
}

// --- U1 clause 1 (#73): one load = four buckets + tally through the wrapper ---
describe("U1 clause 1 (#73): loadInbox", () => {
  it("clause 1: lists each bucket with no repo filter and reads the tally, through the wrapper only", async () => {
    const m = api();
    const r = await loadInbox(m);
    expect(m.calls.inboxList.map(([b]) => b).sort()).toEqual(["Done", "NeedsMe", "Pinned", "Snoozed", "Waiting"]);
    expect(m.calls.inboxList.every(([, repo]) => repo === null)).toBe(true);
    expect(m.calls.inboxCounts).toBe(1);
    expect("ok" in r && r.ok.rows.NeedsMe.map((x) => x.node_id)).toEqual(["PR_1"]);
    expect("ok" in r && r.ok.rows.Done).toEqual([]);
    expect("ok" in r && r.ok.tally).toEqual(TALLY);
  });
});

// --- U1 clause 3 (#73): last good data, distinct states, code-only messages ---
describe("U1 clause 3 (#73): the store keeps the last good data and maps codes", () => {
  it("clause 3: starts loading with no data (not an empty inbox)", () => {
    const s = createInboxScreen(api());
    expect(s.state).toEqual({ status: "loading", data: null, error: null });
  });

  it("clause 3: a failed refresh keeps the last good data and records the code", async () => {
    const m = api();
    const s = createInboxScreen(m);
    await s.refresh();
    const good = s.state.data;
    expect(s.state.status).toBe("loaded");
    m.inboxListImpl = async () => ({ error: "Database" as InboxError });
    await s.refresh();
    expect(s.state).toEqual({ status: "error", data: good, error: "Database" });
  });

  it("clause 3: a partial failure applies nothing (all or nothing)", async () => {
    const m = api();
    const s = createInboxScreen(m);
    await s.refresh();
    m.inbox.rows = { NeedsMe: [inboxRow({ node_id: "PR_NEW" })] };
    m.inboxCountsImpl = async () => ({ error: "MissingMe" as InboxError });
    await s.refresh();
    expect(s.state.error).toBe("MissingMe");
    expect(s.state.data?.rows.NeedsMe.map((r) => r.node_id)).toEqual(["PR_1"]);
  });

  it("clause 3: unknown error values and throws become Unknown; the text is dropped", async () => {
    const m = api();
    m.inboxCountsImpl = async () => {
      throw new Error("raw backend text");
    };
    expect(await loadInbox(m)).toEqual({ error: "Unknown" });
    expect(applyLoad(INITIAL_INBOX_STATE, { error: "raw text" as unknown as InboxError })).toEqual({ status: "error", data: null, error: "Unknown" });
    expect(inboxErrorMessage("DROP TABLE").code).toBe("Unknown");
    for (const msg of Object.values(INBOX_ERROR_MESSAGES)) expect(msg.title + msg.body).not.toMatch(/DROP|raw/);
  });

  it("clause 3: every InboxError code has its own message", () => {
    expect(inboxErrorMessage("MissingMe").title).toBe(INBOX_ERROR_MESSAGES.MissingMe.title);
    expect(inboxErrorMessage("Database").title).toBe(INBOX_ERROR_MESSAGES.Database.title);
    expect(new Set(Object.values(INBOX_ERROR_MESSAGES).map((m) => m.title)).size).toBe(3);
  });

  it("clause 3: overlapping refreshes apply only the latest", async () => {
    const m = api();
    let release!: () => void;
    const slow = new Promise<void>((r) => (release = r));
    const counts = m.inboxCountsImpl;
    m.inboxCountsImpl = async () => {
      await slow;
      return { error: "Database" as InboxError };
    };
    const s = createInboxScreen(m);
    const first = s.refresh();
    m.inboxCountsImpl = counts;
    await s.refresh();
    release();
    await first;
    expect(s.state.status).toBe("loaded");
  });

  it("clause 3: subscribers get the current state at once and every change", async () => {
    const s = createInboxScreen(api());
    const seen: string[] = [];
    const off = s.subscribe((st) => seen.push(st.status));
    await s.refresh();
    off();
    await s.refresh();
    expect(seen).toEqual(["loading", "loaded"]);
  });
});

// --- U1 clause 1 (#73): row meta glyphs and age (never colour alone) ---
describe("U1 clause 1 (#73): row meta", () => {
  const now = Date.parse("2026-11-18T12:00:00Z");
  it("clause 1: formatAge is pure and buckets the age", () => {
    expect(formatAge("2026-11-18T11:59:30Z", now)).toBe("now");
    expect(formatAge("2026-11-18T11:55:00Z", now)).toBe("5m");
    expect(formatAge("2026-11-18T09:00:00Z", now)).toBe("3h");
    expect(formatAge("2026-11-16T12:00:00Z", now)).toBe("2d");
    expect(formatAge("2026-10-21T12:00:00Z", now)).toBe("4w");
    expect(formatAge("2024-11-18T12:00:00Z", now)).toBe("2y");
    expect(formatAge("2026-11-19T12:00:00Z", now)).toBe("now");
    expect(formatAge("not a date", now)).toBe("");
    expect(formatAge(null, now)).toBe("");
  });

  it("clause 1: CI and review glyphs carry distinct icons and labels", () => {
    const ci = ["SUCCESS", "FAILURE", "PENDING", null].map((s) => ciGlyph(s));
    expect(new Set(ci.map((g) => g.icon)).size).toBe(4);
    expect(ci.map((g) => g.label)).toEqual(["CI passing", "CI failing", "CI running", "No CI"]);
    expect(ciGlyph("ERROR").state).toBe("fail");
    expect(ciGlyph("WEIRD").state).toBe("none");
    expect(reviewGlyph("APPROVED")?.icon).toBe("check");
    expect(reviewGlyph("CHANGES_REQUESTED")?.label).toBe("Changes requested");
    expect(reviewGlyph(null)).toBeNull();
    expect(reviewGlyph("WEIRD")).toBeNull();
  });

  it("clause 1: diff parts show stored numbers (0 included) and hide nulls", () => {
    expect(diffParts(10, 2)).toEqual({ add: "+10", del: "−2" });
    expect(diffParts(0, 0)).toEqual({ add: "+0", del: "−0" });
    expect(diffParts(null, 3)).toEqual({ add: null, del: "−3" });
  });
});
