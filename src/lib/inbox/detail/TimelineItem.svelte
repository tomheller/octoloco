<script lang="ts">
  // One activity timeline entry (U9 part 2, item 117). Bot entries render as a
  // compact single line with a BOT tag, never in a human's colour (DESIGN.md).
  import type { TimelineEntry } from "./timeline";

  let { entry }: { entry: TimelineEntry } = $props();
</script>

<li
  class="item"
  class:bot={entry.isBot}
  data-testid="timeline-item"
  data-key={entry.key}
  data-source={entry.source}
>
  <span class="actor">{entry.actor ?? "someone"}</span>
  {#if entry.isBot}<span class="tag">BOT</span>{/if}
  <span class="what">{entry.label}</span>
  <time class="at" datetime={entry.at}>{entry.at}</time>
</li>

<style>
  .item {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--s-2);
    padding: var(--s-2) 0;
    font: var(--t-body);
    color: var(--text);
  }
  .item.bot {
    padding: var(--s-1) 0;
    color: var(--muted);
  }
  .actor {
    font-weight: 600;
  }
  .bot .actor {
    color: var(--bot-fg);
  }
  .tag {
    padding: 0 var(--s-1);
    border-radius: var(--r-xs);
    background: var(--bot-bg);
    color: var(--bot-fg);
    font: var(--t-chip);
  }
  .at {
    margin-left: auto;
    font: var(--t-mono);
    color: var(--muted);
  }
</style>
