// Activity timeline entries (U9 part 2; #117). Pure: merges a PR's stored
// events and submitted reviews into one list, oldest first.
import type { Event, Review } from "../../bindings";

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

function words(code: string): string {
  return code.toLowerCase().replace(/_+/g, " ").trim();
}

/**
 * One entry per stored event and per submitted review, in time order. Ties
 * keep events before reviews, then input order. Entries whose time does not
 * parse, and reviews not yet submitted, are left out.
 */
export function timelineEntries(events: readonly Event[] | null | undefined, reviews: readonly Review[] | null | undefined): TimelineEntry[] {
  const out: (TimelineEntry & { t: number; i: number })[] = [];
  for (const e of events ?? []) {
    const t = Date.parse(e.occurred_at);
    if (Number.isFinite(t))
      out.push({ key: `event:${e.id}`, source: "event", at: e.occurred_at, actor: e.actor_login ?? null, isBot: e.actor_is_bot, label: words(e.kind), t, i: out.length });
  }
  for (const r of reviews ?? []) {
    const t = typeof r.submitted_at === "string" ? Date.parse(r.submitted_at) : NaN;
    if (Number.isFinite(t))
      out.push({ key: `review:${r.id}`, source: "review", at: r.submitted_at as string, actor: r.author_login ?? null, isBot: false, label: `reviewed: ${words(r.state)}`, t, i: out.length });
  }
  out.sort((a, b) => a.t - b.t || a.i - b.i);
  return out.map(({ t: _t, i: _i, ...e }) => e);
}
