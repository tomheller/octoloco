<script lang="ts">
  // A comment's text; a suggested change in it (U66) shows as a small diff.
  import { partsOf } from "./suggest";

  let {
    body,
    was = null,
    cut = false,
  }: {
    body: string;
    /** The lines a suggestion replaces, when they are known. */
    was?: readonly string[] | null;
    /** The text was shortened, so its end is missing. */
    cut?: boolean;
  } = $props();

  const parts = $derived(partsOf(body));
</script>

{#each parts as p, i (i)}
  {@const more = cut && i === parts.length - 1 ? "…" : ""}
  {#if "text" in p}
    <p class="text">{p.text}{more}</p>
  {:else}
    <figure data-testid="suggestion">
      <figcaption>Suggested change</figcaption>
      {#each was ?? [] as l, k (k)}<div class="was"><span class="sign">−</span><code>{l}</code></div>{/each}
      {#each p.suggestion as l, k (k)}<div class="now"><span class="sign">+</span><code>{l}</code></div>{/each}
      {#if !p.suggestion.length && p.whole}<div class="none">{was?.length === 1 ? "Removes this line" : "Removes these lines"}</div>{/if}
      {#if more}<div class="none">…</div>{/if}
    </figure>
  {/if}
{/each}

<style>
  .text { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .text + figure, figure + .text, figure + figure { margin-top: var(--s-2); }
  figure { margin: 0; border: 1px solid var(--border); border-radius: var(--r-sm); overflow: hidden; }
  figcaption { padding: var(--s-1) var(--s-2); border-bottom: 1px solid var(--border); color: var(--muted); font: var(--t-label); }
  figure div { display: grid; grid-template-columns: 20px minmax(0, 1fr); min-height: 18px; font: var(--t-mono); line-height: 18px; }
  code { font: inherit; color: var(--text); white-space: pre-wrap; overflow-wrap: anywhere; tab-size: 4; }
  .sign { text-align: center; user-select: none; }
  .was { background: var(--fail-bg); color: var(--fail-fg); }
  .now { background: var(--ok-bg); color: var(--ok-fg); }
  figure .none { display: block; padding: var(--s-1) var(--s-2); color: var(--muted); }
</style>
