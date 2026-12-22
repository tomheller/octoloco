<script lang="ts">
  // One look for every empty page (U53): what the page is for, why nothing is
  // here yet, and the one step that fills it.
  import type { Snippet } from "svelte";
  import Icon from "../shell/Icon.svelte";

  let {
    icon,
    title,
    body,
    testid,
    children,
  }: {
    icon: string;
    title: string;
    body: string;
    testid?: string;
    /** The buttons that fill the page. */
    children?: Snippet;
  } = $props();
</script>

<div class="empty-state" data-testid={testid}>
  <span class="badge" aria-hidden="true"><Icon name={icon} size={26} /></span>
  <strong>{title}</strong>
  <span class="body">{body}</span>
  {#if children}<span class="acts">{@render children()}</span>{/if}
</div>

<style>
  .empty-state { display: flex; flex-direction: column; align-items: center; gap: var(--s-2); padding: var(--s-10) var(--s-5); text-align: center; border: 1px dashed var(--border-2); border-radius: var(--r-lg); background: var(--surface); color: var(--text); font: var(--t-body); }
  .badge { display: inline-flex; align-items: center; justify-content: center; width: 56px; height: 56px; border-radius: var(--r-pill); background: var(--needs-bg); color: var(--needs-fg); margin-bottom: var(--s-2); }
  strong { font: var(--t-heading); }
  .body { max-width: 52ch; color: var(--text-2); }
  .acts { display: inline-flex; flex-wrap: wrap; justify-content: center; gap: var(--s-2); margin-top: var(--s-3); }
</style>
