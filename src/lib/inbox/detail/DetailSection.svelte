<script lang="ts">
  // One titled section of the PR detail pane (U9, item 117). Every section
  // (Overview, Activity timeline, and later Review threads, Checks, Files
  // changed) wraps its body in this so they share heading and spacing.
  import type { Snippet } from "svelte";

  let { id, title, compact = false, hideTitle = false, children }: { id: string; title: string; compact?: boolean; hideTitle?: boolean; children: Snippet } = $props();
</script>

<section class="section" class:compact data-testid={`detail-section-${id}`} aria-labelledby={`detail-h-${id}`}>
  <h3 id={`detail-h-${id}`} class:hidden={hideTitle}>{title}</h3>
  <div class="sbody">{@render children()}</div>
</section>

<style>
  /* Flat: a quiet label over the body, no card. Every tab's sections share it. */
  .section {
    margin: 0 0 var(--s-7);
  }
  h3 {
    margin: 0 0 var(--s-3);
    font: var(--t-chip);
    font-weight: 500;
    color: var(--muted);
  }
  /* The tab already names it; kept for screen readers. */
  .hidden { position: absolute; width: 1px; height: 1px; margin: -1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .compact { margin-bottom: var(--s-5); }
  .compact h3 { margin-bottom: var(--s-2); }
</style>
