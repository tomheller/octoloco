// Inbox view model (U1, U6; #63).
//
// Pure: no Svelte, no network, no clock. It maps what the backend returned
// (`inbox_list` rows per bucket and the `inbox_counts` tally, both typed by
// the generated `bindings.ts`) to what the inbox screen draws:
//
//   - four sections in a fixed order: Needs me, Pinned, Waiting, Done;
//     Waiting and Done start collapsed (DESIGN.md "Inbox anatomy");
//   - one reason chip per row, from a single REASONS map (DESIGN.md
//     "Primary reason"); every chip carries a label, a one-line explanation
//     and an icon name besides its colour tone, so no reason is told apart
//     by colour alone;
//   - a headline: the inbox-zero empty state when nothing needs me,
//     otherwise "N left".
//
// Counts come from the tally, never from the list length. The tally is the
// backend's authoritative count of every PR in a bucket; a list may be
// shorter (paged, filtered by repo, or fetched at a different moment). So a
// section's `count` and the headline always follow the tally, and `rows` is
// whatever list was passed, shown as is. When the two disagree the tally
// wins: e.g. tally.needs_me = 0 with a stale non-empty list still yields the
// inbox-zero headline. Tally values are clamped to whole numbers >= 0.

import type { Bucket, InboxRow, InboxTally } from "../bindings";

/** Colour tones; each maps to the `--{tone}-bg` / `--{tone}-fg` token pair in design/tokens.css. */
export type ChipTone = "needs" | "attn" | "fail" | "ok" | "wait" | "neutral";

/** The 14 reason codes `src-tauri/src/inbox/derive.rs` (`Reason::as_str`) emits. */
export type ReasonCode =
  | "REVIEW_REQUESTED"
  | "RE_REVIEW_REQUESTED"
  | "NEW_COMMITS_SINCE_MY_REVIEW"
  | "NEW_REPLIES_IN_MY_THREADS"
  | "MENTIONED"
  | "CHANGES_REQUESTED"
  | "CI_FAILING"
  | "MERGE_CONFLICT"
  | "UNRESOLVED_THREADS"
  | "READY_TO_MERGE"
  | "AWAITING_REVIEWERS"
  | "AWAITING_AUTHOR"
  | "CI_PENDING"
  | "BEHIND_BASE"
  | "DRAFT";

export interface ReasonSpec {
  label: string;
  /** One line, no trailing newline. */
  explanation: string;
  /** Icon / shape name (design icon set); never omitted, so colour is never the only signal. */
  icon: string;
  tone: ChipTone;
}

export interface ReasonChip extends ReasonSpec {
  /** The raw reason string the backend sent. */
  code: string;
  /** False for a reason this build does not know (neutral fallback chip). */
  known: boolean;
  /** CSS custom property names, e.g. `--needs-bg`. */
  bgToken: string;
  fgToken: string;
}

/**
 * The single REASONS map (DESIGN.md "Component inventory"). Icons and tones
 * follow DESIGN.md's reason table, except Awaiting reviewers uses `users`
 * (DESIGN.md says `eye`) so that it does not share Review requested's shape
 * and differ from it only by colour.
 */
export const REASONS: Readonly<Record<ReasonCode, ReasonSpec>> = {
  REVIEW_REQUESTED: {
    label: "Review requested",
    explanation: "You or your team were asked to review and haven't yet.",
    icon: "eye",
    tone: "needs",
  },
  RE_REVIEW_REQUESTED: {
    label: "Re-review requested",
    explanation: "You were asked to review again after your last review.",
    icon: "rereview",
    tone: "needs",
  },
  NEW_COMMITS_SINCE_MY_REVIEW: {
    label: "New commits",
    explanation: "Commits were pushed after your last review.",
    icon: "commit",
    tone: "needs",
  },
  NEW_REPLIES_IN_MY_THREADS: {
    label: "New replies",
    explanation: "Someone replied in a thread you started or joined.",
    icon: "reply",
    tone: "needs",
  },
  MENTIONED: {
    label: "Mentioned",
    explanation: "You or your team were @mentioned since you last looked.",
    icon: "at",
    tone: "needs",
  },
  CHANGES_REQUESTED: {
    label: "Changes requested",
    explanation: "A reviewer requested changes on your PR.",
    icon: "changes",
    tone: "attn",
  },
  CI_FAILING: {
    label: "CI failing",
    explanation: "Checks on your PR's latest commit are failing.",
    icon: "xc",
    tone: "fail",
  },
  MERGE_CONFLICT: {
    label: "Merge conflict",
    explanation: "Your PR conflicts with its base branch and can't merge.",
    icon: "conflict",
    tone: "fail",
  },
  UNRESOLVED_THREADS: {
    label: "Unresolved threads",
    explanation: "Open review threads on your PR are waiting on your reply.",
    icon: "thread",
    tone: "attn",
  },
  READY_TO_MERGE: {
    label: "Ready to merge",
    explanation: "Your PR is approved, green and mergeable.",
    icon: "cc",
    tone: "ok",
  },
  BEHIND_BASE: {
    label: "Behind base",
    explanation: "Your PR is out of date with its base branch; update it before merging.",
    icon: "behind",
    tone: "wait",
  },
  AWAITING_REVIEWERS: {
    label: "Awaiting reviewers",
    explanation: "Your PR is waiting for reviewers to respond.",
    icon: "users",
    tone: "wait",
  },
  AWAITING_AUTHOR: {
    label: "Awaiting author",
    explanation: "You reviewed; the author has the next move.",
    icon: "user",
    tone: "wait",
  },
  CI_PENDING: {
    label: "CI pending",
    explanation: "Checks on your PR's latest commit are still running.",
    icon: "pend",
    tone: "wait",
  },
  DRAFT: {
    label: "Draft",
    explanation: "Your PR is a draft and not yet ready for review.",
    icon: "draft",
    tone: "wait",
  },
};

/** Neutral fallback for a reason string this build does not know. */
export const UNKNOWN_REASON: Readonly<ReasonSpec> = {
  label: "Other",
  explanation: "Octoloco doesn't recognise this reason yet.",
  icon: "none",
  tone: "neutral",
};

function isReasonCode(code: string): code is ReasonCode {
  return Object.prototype.hasOwnProperty.call(REASONS, code);
}

/** Chip for any reason string; never throws, unknown or malformed input gets the neutral chip. */
export function reasonChip(code: unknown): ReasonChip {
  const raw = typeof code === "string" ? code : "";
  const known = isReasonCode(raw);
  const spec = known ? REASONS[raw] : UNKNOWN_REASON;
  return {
    ...spec,
    code: raw,
    known,
    bgToken: `--${spec.tone}-bg`,
    fgToken: `--${spec.tone}-fg`,
  };
}

/** Section order, top to bottom. */
export const SECTION_ORDER: readonly Bucket[] = ["NeedsMe", "Pinned", "Waiting", "Done", "Snoozed"];

const SECTION_TITLES: Readonly<Record<Bucket, string>> = {
  NeedsMe: "Needs me",
  Pinned: "Pinned",
  Waiting: "Waiting",
  Done: "Done",
  Snoozed: "Snoozed",
};

const COLLAPSED_BY_DEFAULT: Readonly<Record<Bucket, boolean>> = {
  NeedsMe: false,
  Pinned: false,
  Waiting: true,
  Done: true,
  Snoozed: true,
};

const TALLY_KEY: Readonly<Record<Bucket, keyof InboxTally>> = {
  NeedsMe: "needs_me",
  Pinned: "pinned",
  Waiting: "waiting",
  Done: "done",
  Snoozed: "snoozed",
};

export interface InboxRowView {
  row: InboxRow;
  chip: ReasonChip;
}

export interface InboxSection {
  bucket: Bucket;
  title: string;
  /** From the tally (see the header note). */
  count: number;
  collapsed: boolean;
  rows: InboxRowView[];
}

export type InboxHeadline =
  | { kind: "inbox-zero"; title: string; body: string }
  | { kind: "left"; count: number; text: string };

export interface InboxViewModel {
  sections: InboxSection[];
  headline: InboxHeadline;
}

export interface InboxViewInput {
  tally: InboxTally;
  /** Rows per bucket as `inbox_list` returned them; a missing bucket is empty. */
  rows?: Partial<Record<Bucket, readonly InboxRow[]>>;
}

function wholeCount(n: unknown): number {
  return typeof n === "number" && Number.isFinite(n) && n > 0 ? Math.floor(n) : 0;
}

/** Headline from the Needs-me count: inbox-zero empty state at 0, otherwise "N left". */
export function inboxHeadline(needsMe: number): InboxHeadline {
  const count = wholeCount(needsMe);
  if (count === 0) {
    return {
      kind: "inbox-zero",
      title: "Inbox zero",
      body: "Nothing needs you right now. Anything new will land here on its own.",
    };
  }
  return { kind: "left", count, text: `${count} left` };
}

export function inboxViewModel(input: InboxViewInput): InboxViewModel {
  const sections = SECTION_ORDER.map((bucket): InboxSection => ({
    bucket,
    title: SECTION_TITLES[bucket],
    count: wholeCount(input.tally[TALLY_KEY[bucket]]),
    collapsed: COLLAPSED_BY_DEFAULT[bucket],
    rows: (input.rows?.[bucket] ?? []).map((row) => ({ row, chip: reasonChip(row.reason) })),
  }));
  return { sections, headline: inboxHeadline(input.tally.needs_me) };
}

/** What the detail pane's "Why is this here?" disclosure shows for one row. */
export interface WhyHere {
  /** Which list the PR is in, and what put it there. */
  headline: string;
  /** Your part in this PR. */
  role: string;
  /** Other reasons that also matched, highest priority first (never the primary one). */
  also: ReasonChip[];
  /** Local facts that shape where it sits (pinned, stale). */
  notes: string[];
}

const ROLE_SENTENCE: Readonly<Record<string, string>> = {
  AUTHOR: "You are the author.",
  REVIEWER: "You are a reviewer: asked to review, or you already have.",
  BOTH: "You are the author and a reviewer.",
  NONE: "You are neither the author nor a reviewer, so this can only wait.",
};

/** The explainer for a row: `reasons` is every code the engine matched (empty when unknown). */
export function whyHere(
  row: { bucket: string; reason: string; my_role: string; pinned: boolean; is_stale: boolean },
  reasons: readonly string[],
): WhyHere {
  const primary = reasonChip(row.reason);
  const list = row.bucket === "NEEDS_ME" ? "Needs me" : "Waiting";
  const seen = new Set<string>([row.reason]);
  const also: ReasonChip[] = [];
  for (const code of reasons) {
    if (seen.has(code)) continue;
    seen.add(code);
    also.push(reasonChip(code));
  }
  const notes: string[] = [];
  if (row.pinned) notes.push("You pinned it, so it also sits in Pinned.");
  if (row.is_stale) notes.push("It is stale: nothing has happened on it for longer than your stale limit.");
  return {
    headline: `It is in ${list} because of “${primary.label}”.`,
    role: ROLE_SENTENCE[row.my_role] ?? ROLE_SENTENCE.NONE,
    also,
    notes,
  };
}

/** Most segments the daily progress bar shows; more PRs than this are scaled down. */
export const MAX_SEGMENTS = 24;

/**
 * The daily progress bar as segments, one per PR asked of you today, the first
 * `cleared` of them filled. Past [`MAX_SEGMENTS`] the bar is scaled, so a done
 * count above zero always fills at least one segment and a count short of the
 * total never fills them all.
 */
export function progressSegments(cleared: number, total: number): boolean[] {
  const t = Math.max(0, Math.floor(total));
  if (t === 0) return [];
  const c = Math.min(t, Math.max(0, Math.floor(cleared)));
  if (t <= MAX_SEGMENTS) return Array.from({ length: t }, (_, i) => i < c);
  let filled = Math.round((c / t) * MAX_SEGMENTS);
  if (c > 0) filled = Math.max(filled, 1);
  if (c < t) filled = Math.min(filled, MAX_SEGMENTS - 1);
  return Array.from({ length: MAX_SEGMENTS }, (_, i) => i < filled);
}

/** The quick filter pills over the list: each is a set of reason codes, so it rides on the reason filters. */
export const QUICK_SCOPES: ReadonlyArray<{ id: string; label: string; codes: readonly ReasonCode[] }> = [
  {
    id: "reviews",
    label: "Reviews",
    codes: ["REVIEW_REQUESTED", "RE_REVIEW_REQUESTED", "NEW_COMMITS_SINCE_MY_REVIEW", "NEW_REPLIES_IN_MY_THREADS", "MENTIONED"],
  },
  {
    id: "mine",
    label: "My PRs",
    codes: ["CHANGES_REQUESTED", "CI_FAILING", "MERGE_CONFLICT", "UNRESOLVED_THREADS", "READY_TO_MERGE"],
  },
  { id: "ci", label: "CI", codes: ["CI_FAILING", "CI_PENDING"] },
];

/** The codes of `scope` that some listed row has; a pill with none is disabled. */
export function scopeCodes(codes: readonly string[], present: ReadonlySet<string>): string[] {
  return codes.filter((c) => present.has(c));
}

/** True when the switched-on reasons are exactly `codes` (order does not matter). */
export function sameCodes(on: readonly string[], codes: readonly string[]): boolean {
  return on.length === codes.length && codes.every((c) => on.includes(c));
}
