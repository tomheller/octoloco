<script lang="ts">
  // Activity timeline (U9 part 2, item 117): the PR's stored events and
  // submitted reviews, newest first, one TimelineItem per entry, with a
  // divider between what is new since the user last looked and the rest.
  import type { Event, Review } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";
  import TimelineItem from "./TimelineItem.svelte";
  import { timelineEntries } from "./timeline";

  let {
    events = [],
    reviews = [],
    newEvents = null,
    now = Date.now(),
  }: {
    events?: readonly Event[];
    reviews?: readonly Review[];
    /** The row's count of events after last_viewed_at; the newest that many are "new". */
    newEvents?: number | null;
    now?: number;
  } = $props();

  const entries = $derived(timelineEntries(events, reviews).reverse());
  /** The oldest of the new events; the divider goes right under it. */
  const lastNew = $derived.by(() => {
    const n = typeof newEvents === "number" && newEvents > 0 ? Math.floor(newEvents) : 0;
    const key = n === 0 ? null : (timelineEntries(events, []).slice(-n)[0]?.key ?? null);
    // A review's event is listed as the review itself.
    return key === null || entries.some((e) => e.key === key) ? key : key.replace(/^event:/, "review:");
  });
</script>

<DetailSection id="activity" title="Activity timeline" hideTitle>
  {#if entries.length}
    <ol class="timeline" data-testid="detail-timeline">
      {#each entries as entry, i (entry.key)}
        <TimelineItem {entry} {now} />
        {#if entry.key === lastNew && i < entries.length - 1}
          <li class="divider" data-testid="timeline-new"><span>New since you last looked ↑</span></li>
        {/if}
      {/each}
    </ol>
  {:else}
    <p class="none" data-testid="detail-timeline-empty">No activity stored yet.</p>
  {/if}
</DetailSection>

<style>
  .timeline { margin: 0; padding: 0; list-style: none; }
  .divider {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    padding: var(--s-2) 0;
    font: var(--t-chip);
    color: var(--needs-fg);
  }
  .divider::before,
  .divider::after { content: ""; height: 1px; background: var(--needs); flex: 0 0 24px; }
  .divider::after { flex: 1; }
  .none { margin: 0; color: var(--muted); font: var(--t-body); }
</style>
