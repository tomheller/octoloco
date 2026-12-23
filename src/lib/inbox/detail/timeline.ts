// Activity timeline entries (U9 part 2; #117). Pure: merges a PR's stored
// events and submitted reviews into one list, oldest first.
import type { Event, Review } from "../../bindings";
import { actorFromLogin } from "../../ui/avatar";
import { formatAge } from "../rowMeta";

export interface TimelineEntry {
  /** `event:<id>` or `review:<id>`; unique within one PR. */
  key: string;
  source: "event" | "review";
  /** ISO time the entry happened. */
  at: string;
  actor: string | null;
  isBot: boolean;
  /** Short text, e.g. "force pushed" or "reviewed: approved". */
  label: string;
}

/** Event kinds whose own name does not read as something a person did. */
const LABELS: Record<string, string> = { REVIEW: "reviewed", COMMENT: "commented" };

function words(code: string): string {
  return code.toLowerCase().replace(/_+/g, " ").trim();
}

/**
 * One entry per stored event and per submitted review, in time order. Ties
 * keep events before reviews, then input order. Entries whose time does not
 * parse, and reviews not yet submitted, are left out. A review is also stored
 * as an event with the same id; the review, which says more, is the one kept.
 */
export function timelineEntries(events: readonly Event[] | null | undefined, reviews: readonly Review[] | null | undefined): TimelineEntry[] {
  const out: (TimelineEntry & { t: number; i: number })[] = [];
  const submitted = new Set((reviews ?? []).filter((r) => Number.isFinite(Date.parse(r.submitted_at ?? ""))).map((r) => r.id));
  for (const e of events ?? []) {
    const t = Date.parse(e.occurred_at);
    if (Number.isFinite(t) && !(e.kind === "REVIEW" && submitted.has(e.id)))
      out.push({ key: `event:${e.id}`, source: "event", at: e.occurred_at, actor: e.actor_login ?? null, isBot: e.actor_is_bot, label: LABELS[e.kind] ?? words(e.kind), t, i: out.length });
  }
  for (const r of reviews ?? []) {
    const t = typeof r.submitted_at === "string" ? Date.parse(r.submitted_at) : NaN;
    if (Number.isFinite(t))
      out.push({ key: `review:${r.id}`, source: "review", at: r.submitted_at as string, actor: r.author_login ?? null, isBot: actorFromLogin(r.author_login).kind === "bot", label: `reviewed: ${words(r.state)}`, t, i: out.length });
  }
  out.sort((a, b) => a.t - b.t || a.i - b.i);
  return out.map(({ t: _t, i: _i, ...e }) => e);
}

/** The icon (shell/Icon.svelte) and tone for an entry's label. */
export function entryMark(label: string): { icon: string; tone: "ok" | "attn" | "neutral" } {
  const marks: Record<string, [string, "ok" | "attn" | "neutral"]> = {
    "commit pushed": ["commit", "neutral"],
    "force pushed": ["sync", "attn"],
    "review requested": ["eye", "neutral"],
    "ready for review": ["eye", "neutral"],
    merged: ["merged", "ok"],
    closed: ["closed", "neutral"],
    reopened: ["open", "neutral"],
    commented: ["reply", "neutral"],
    reviewed: ["eye", "neutral"],
    "reviewed: approved": ["check", "ok"],
    "reviewed: changes requested": ["changes", "attn"],
    "reviewed: commented": ["reply", "neutral"],
  };
  const [icon, tone] = marks[label] ?? ["dash", "neutral"];
  return { icon, tone };
}

/** "3h ago" for an ISO time; "just now" under a minute, "" if unparsable. */
export function timeAgo(iso: string, nowMs: number): string {
  const age = formatAge(iso, nowMs);
  return age === "" ? "" : age === "now" ? "just now" : `${age} ago`;
}

/** The full local date and time, for the tooltip. */
export function fullTime(iso: string): string {
  const t = Date.parse(iso);
  return Number.isFinite(t) ? new Date(t).toLocaleString() : iso;
}
