<script lang="ts">
  // "Why is this here?": the row's primary reason is already the chip; this
  // adds your role, every other reason that also matched (the engine keeps
  // them all, the row shows one) and the local facts that shape its place.
  import type { InboxRow } from "../../bindings";
  import { whyHere } from "../viewModel";

  let { row, reasons = [] }: { row: InboxRow; reasons?: readonly string[] } = $props();

  const why = $derived(whyHere(row, reasons));
</script>

<details class="whyhere" data-testid="why-here">
  <summary data-testid="why-here-toggle">Why is this here?</summary>
  <div class="body">
    <p data-testid="why-here-headline">{why.headline}</p>
    <p data-testid="why-here-role">{why.role}</p>
    {#if why.also.length > 0}
      <p class="lead">Also true:</p>
      <ul data-testid="why-here-also">
        {#each why.also as chip (chip.code)}
          <li data-reason={chip.code}><strong>{chip.label}</strong> <span>{chip.explanation}</span></li>
        {/each}
      </ul>
    {/if}
    {#each why.notes as note}
      <p data-testid="why-here-note">{note}</p>
    {/each}
  </div>
</details>

<style>
  .whyhere { margin: 0 0 var(--s-2); color: var(--text-2); font: var(--t-body); }
  summary { cursor: pointer; color: var(--muted); width: fit-content; }
  summary:hover { color: var(--text); }
  .body { margin-top: var(--s-2); padding-left: var(--s-3); border-left: 2px solid var(--border); }
  p { margin: 0 0 var(--s-1); }
  .lead { margin-top: var(--s-2); color: var(--muted); }
  ul { margin: 0 0 var(--s-1); padding-left: var(--s-4); }
  li { margin: 0 0 var(--s-1); }
  li strong { color: var(--text); font-weight: 600; }
</style>
