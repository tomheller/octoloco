// U1 / U6 (#63): the inbox view model is pure and fully table-tested.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Bucket, InboxRow_Serialize, InboxTally } from "../bindings";
import { inboxRow } from "./fixtures";
import {
  REASONS,
  SECTION_ORDER,
  UNKNOWN_REASON,
  inboxHeadline,
  inboxViewModel,
  reasonChip,
  type ReasonCode,
} from "./viewModel";

// The 15 reason strings `Reason::as_str` in src-tauri/src/inbox/derive.rs
// emits (docs/sync-design.md section 2). Pinned here on purpose: the Rust side
// must match this list; if derive.rs gains or renames a reason, update this
// constant and REASONS together.
const RUST_REASON_CODES: readonly ReasonCode[] = [
  "REVIEW_REQUESTED",
  "RE_REVIEW_REQUESTED",
  "NEW_COMMITS_SINCE_MY_REVIEW",
  "NEW_REPLIES_IN_MY_THREADS",
  "MENTIONED",
  "CHANGES_REQUESTED",
  "CI_FAILING",
  "MERGE_CONFLICT",
  "UNRESOLVED_THREADS",
  "READY_TO_MERGE",
  "AWAITING_REVIEWERS",
  "AWAITING_AUTHOR",
  "CI_PENDING",
  "BEHIND_BASE",
  "DRAFT",
];

const TONES = ["needs", "attn", "fail", "ok", "wait", "neutral"];

// Rows come from the shared fixture helper (#71); never build one inline.
const row = (n: number, reason: string, bucket = "NEEDS_ME"): InboxRow_Serialize =>
  inboxRow({
    node_id: `PR_${n}`,
    number: n,
    title: `PR ${n}`,
    url: `https://github.com/acme/app/pull/${n}`,
    bucket,
    reason,
  });

const tally = (over: Partial<InboxTally> = {}): InboxTally => ({
  needs_me: 0,
  pinned: 0,
  waiting: 0,
  done: 0,
  snoozed: 0,
  ...over,
});

// --- U1 clause 1 (#63): four sections in order, counts equal the tally, Waiting and Done collapsed ---
describe("U1 clause 1 (#63): sections", () => {
  it("clause 1: sections come in order Needs me, Pinned, Waiting, Done", () => {
    const vm = inboxViewModel({ tally: tally() });
    expect(vm.sections.map((s) => s.bucket)).toEqual(["NeedsMe", "Pinned", "Waiting", "Done", "Snoozed"]);
    expect(vm.sections.map((s) => s.title)).toEqual(["Needs me", "Pinned", "Waiting", "Done", "Snoozed"]);
    expect(SECTION_ORDER).toEqual(["NeedsMe", "Pinned", "Waiting", "Done", "Snoozed"]);
  });

  it("clause 1: each section count equals its tally field", () => {
    const t = tally({ needs_me: 3, pinned: 2, waiting: 7, done: 11, snoozed: 0 });
    const rows: Partial<Record<Bucket, InboxRow_Serialize[]>> = {
      NeedsMe: [row(1, "REVIEW_REQUESTED"), row(2, "CI_FAILING"), row(3, "MENTIONED")],
      Pinned: [row(4, "DRAFT", "WAITING"), row(1, "REVIEW_REQUESTED")],
      Waiting: Array.from({ length: 7 }, (_, i) => row(10 + i, "CI_PENDING", "WAITING")),
      Done: Array.from({ length: 11 }, (_, i) => row(20 + i, "READY_TO_MERGE")),
    };
    const vm = inboxViewModel({ tally: t, rows });
    expect(vm.sections.map((s) => s.count)).toEqual([3, 2, 7, 11, 0]);
    expect(vm.sections.map((s) => s.rows.length)).toEqual([3, 2, 7, 11, 0]);
    expect(vm.sections[0].rows.map((r) => r.chip.label)).toEqual(["Review requested", "CI failing", "Mentioned"]);
  });

  it("clause 1: Waiting and Done are collapsed by default, Needs me and Pinned open", () => {
    const vm = inboxViewModel({ tally: tally({ needs_me: 1, pinned: 1, waiting: 1, done: 1, snoozed: 0 }) });
    const collapsed = Object.fromEntries(vm.sections.map((s) => [s.bucket, s.collapsed]));
    expect(collapsed).toEqual({ NeedsMe: false, Pinned: false, Waiting: true, Done: true, Snoozed: true });
  });

  it("clause 1: missing buckets in rows yield empty row lists, counts still from the tally", () => {
    const vm = inboxViewModel({ tally: tally({ waiting: 4 }), rows: { NeedsMe: [] } });
    expect(vm.sections.map((s) => s.rows.length)).toEqual([0, 0, 0, 0, 0]);
    expect(vm.sections[2].count).toBe(4);
  });

  // Defined behaviour: the tally is authoritative for counts and the headline;
  // the list is shown as given (it may be paged or fetched at another moment).
  it("clause 1: a Needs me tally that disagrees with the list length wins for count and headline", () => {
    const longer = inboxViewModel({ tally: tally({ needs_me: 5 }), rows: { NeedsMe: [row(1, "MENTIONED")] } });
    expect(longer.sections[0].count).toBe(5);
    expect(longer.sections[0].rows).toHaveLength(1);
    expect(longer.headline).toEqual({ kind: "left", count: 5, text: "5 left" });

    const stale = inboxViewModel({
      tally: tally({ needs_me: 0 }),
      rows: { NeedsMe: [row(1, "MENTIONED"), row(2, "DRAFT")] },
    });
    expect(stale.sections[0].count).toBe(0);
    expect(stale.sections[0].rows).toHaveLength(2);
    expect(stale.headline.kind).toBe("inbox-zero");
  });

  it("clause 1: malformed tally values are clamped to whole numbers >= 0", () => {
    const vm = inboxViewModel({ tally: { needs_me: -2, pinned: 2.7, waiting: Number.NaN, done: Infinity, snoozed: 0 } });
    expect(vm.sections.map((s) => s.count)).toEqual([0, 2, 0, 0, 0]);
  });
});

// --- U1 clause 2 (#63): every one of the 14 reason codes has label, explanation and a shape; unknown is neutral ---
describe("U1 clause 2 (#63): reason chips", () => {
  it("clause 2: REASONS covers exactly the 15 codes pinned from derive.rs", () => {
    expect(RUST_REASON_CODES).toHaveLength(15);
    expect(new Set(RUST_REASON_CODES).size).toBe(15);
    expect(Object.keys(REASONS).sort()).toEqual([...RUST_REASON_CODES].sort());
  });

  it.each(RUST_REASON_CODES.map((c) => [c]))(
    "clause 2: %s has a label, a one-line explanation, an icon and a semantic tone token",
    (code) => {
      const chip = reasonChip(code);
      expect(chip.known).toBe(true);
      expect(chip.code).toBe(code);
      expect(chip.label.trim()).not.toBe("");
      expect(chip.explanation.trim()).not.toBe("");
      expect(chip.explanation).not.toMatch(/\n/);
      expect(chip.icon.trim()).not.toBe("");
      expect(TONES).toContain(chip.tone);
      expect(chip.tone).not.toBe("neutral");
      expect(chip.bgToken).toBe(`--${chip.tone}-bg`);
      expect(chip.fgToken).toBe(`--${chip.tone}-fg`);
      expect(chip.bgToken).not.toMatch(/#/);
    },
  );

  it("clause 2: no two codes are told apart by colour alone (icons and labels are all distinct)", () => {
    const chips = RUST_REASON_CODES.map((c) => reasonChip(c));
    for (let i = 0; i < chips.length; i++) {
      for (let j = i + 1; j < chips.length; j++) {
        expect(chips[i].icon, `${chips[i].code} vs ${chips[j].code}`).not.toBe(chips[j].icon);
        expect(chips[i].label, `${chips[i].code} vs ${chips[j].code}`).not.toBe(chips[j].label);
      }
    }
  });

  it("clause 2: every tone token used exists in design/tokens.css", () => {
    const css = readFileSync("design/tokens.css", "utf8");
    for (const c of [...RUST_REASON_CODES, "SOMETHING_NEW"]) {
      const chip = reasonChip(c);
      expect(css).toContain(`${chip.bgToken}:`);
      expect(css).toContain(`${chip.fgToken}:`);
    }
  });

  it.each([["BEHIND_HEAD"], [""], ["review_requested"], ["__proto__"], ["toString"]])(
    "clause 2: unknown reason %j falls back to the neutral chip without throwing",
    (code) => {
      let chip!: ReturnType<typeof reasonChip>;
      expect(() => {
        chip = reasonChip(code);
      }).not.toThrow();
      expect(chip.known).toBe(false);
      expect(chip.code).toBe(code);
      expect(chip.tone).toBe("neutral");
      expect(chip.label).toBe(UNKNOWN_REASON.label);
      expect(chip.explanation).toBe(UNKNOWN_REASON.explanation);
      expect(chip.icon).toBe(UNKNOWN_REASON.icon);
      expect(chip.bgToken).toBe("--neutral-bg");
    },
  );

  it("clause 2: non-string reasons also get the neutral chip, and a row with one renders", () => {
    expect(reasonChip(undefined).tone).toBe("neutral");
    expect(reasonChip(42).known).toBe(false);
    const vm = inboxViewModel({ tally: tally({ needs_me: 1 }), rows: { NeedsMe: [row(1, "FUTURE_REASON")] } });
    expect(vm.sections[0].rows[0].chip.label).toBe("Other");
  });
});

// --- U6 clause 3 (#63): zero Needs me gives the inbox-zero empty state, otherwise "N left" ---
describe("U6 clause 3 (#63): headline", () => {
  it("clause 3: zero Needs me returns the inbox-zero empty state", () => {
    const vm = inboxViewModel({ tally: tally({ pinned: 2, waiting: 3, done: 9 }) });
    expect(vm.headline).toEqual({
      kind: "inbox-zero",
      title: "Inbox zero",
      body: "Nothing needs you right now. Anything new will land here on its own.",
    });
  });

  it.each([
    [1, "1 left"],
    [2, "2 left"],
    [37, "37 left"],
  ])("clause 3: %i Needs me gives the headline %j", (n, text) => {
    const vm = inboxViewModel({ tally: tally({ needs_me: n }) });
    expect(vm.headline).toEqual({ kind: "left", count: n, text });
  });

  it("clause 3: inboxHeadline treats negative or non-finite counts as inbox zero", () => {
    expect(inboxHeadline(-1).kind).toBe("inbox-zero");
    expect(inboxHeadline(Number.NaN).kind).toBe("inbox-zero");
    expect(inboxHeadline(0).kind).toBe("inbox-zero");
  });
});
