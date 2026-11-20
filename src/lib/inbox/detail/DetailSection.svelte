<script lang="ts">
  // One titled section of the PR detail pane (U9, item 117). Every section
  // (Overview, Activity timeline, and later Review threads, Checks, Files
  // changed) wraps its body in this so they share heading and spacing.
  import type { Snippet } from "svelte";

  let { id, title, children }: { id: string; title: string; children: Snippet } = $props();
</script>

<section class="section" data-testid={`detail-section-${id}`} aria-labelledby={`detail-h-${id}`}>
  <h3 id={`detail-h-${id}`}>{title}</h3>
  {@render children()}
</section>

<style>
  .section {
    padding: var(--s-4) 0;
    border-top: 1px solid var(--border);
  }
  h3 {
    margin: 0 0 var(--s-3);
    font: var(--t-label);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
</style>
