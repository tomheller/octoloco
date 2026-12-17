<script lang="ts">
  // One titled section of the PR detail pane (U9, item 117). Every section
  // (Overview, Activity timeline, and later Review threads, Checks, Files
  // changed) wraps its body in this so they share heading and spacing.
  import type { Snippet } from "svelte";

  let { id, title, compact = false, children }: { id: string; title: string; compact?: boolean; children: Snippet } = $props();
</script>

<section class="section" class:compact data-testid={`detail-section-${id}`} aria-labelledby={`detail-h-${id}`}>
  <h3 id={`detail-h-${id}`}>{title}</h3>
  <div class="sbody">{@render children()}</div>
</section>

<style>
  /* A card: a heading strip over the body. Every tab's sections share it. */
  .section {
    margin: 0 0 var(--s-4);
    border: 1px solid var(--border);
    border-radius: var(--r-lg);
    background: var(--surface);
    overflow: hidden;
  }
  h3 {
    margin: 0;
    padding: var(--s-3) var(--s-4);
    border-bottom: 1px solid var(--border);
    font: var(--t-heading);
    color: var(--text);
  }
  .sbody { padding: var(--s-4); }
  .compact h3 { padding: var(--s-2) var(--s-4); font-size: 13.5px; }
  .compact .sbody { padding: var(--s-3) var(--s-4); }
</style>
