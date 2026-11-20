<script lang="ts">
  // Activity timeline (U9 part 2, item 117): the PR's stored events and
  // submitted reviews, oldest first, one TimelineItem per entry.
  import type { Event, Review } from "../../bindings";
  import DetailSection from "./DetailSection.svelte";
  import TimelineItem from "./TimelineItem.svelte";
  import { timelineEntries } from "./timeline";

  let { events = [], reviews = [] }: { events?: readonly Event[]; reviews?: readonly Review[] } = $props();

  const entries = $derived(timelineEntries(events, reviews));
</script>

<DetailSection id="activity" title="Activity timeline">
  {#if entries.length}
    <ol class="timeline" data-testid="detail-timeline">
      {#each entries as entry (entry.key)}
        <TimelineItem {entry} />
      {/each}
    </ol>
  {:else}
    <p class="none" data-testid="detail-timeline-empty">No activity stored yet.</p>
  {/if}
</DetailSection>

<style>
  .timeline {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .none {
    margin: 0;
    color: var(--muted);
    font: var(--t-body);
  }
</style>
