<script lang="ts">
  // What someone wrote on GitHub, in the app's own type (U78). Links open in
  // the browser; pictures are links, so nothing is loaded from elsewhere.
  import { openExternal, type OpenUrl } from "../opener";
  import { markdownOf, type Block, type Inline } from "./markdown";

  let { text, open = openExternal }: { text: string; open?: OpenUrl } = $props();
  const all = $derived(markdownOf(text));
</script>

{#snippet inline(list: Inline[])}
  {#each list as n, i (i)}{#if n.t === "text"}{n.s}{:else if n.t === "code"}<code>{n.s}</code>{:else if n.t === "a"}<a href={n.url} title={n.url} onclick={(e) => { e.preventDefault(); void open(n.url); }}>{@render inline(n.c)}</a>{:else if n.t === "b"}<strong>{@render inline(n.c)}</strong>{:else if n.t === "i"}<em>{@render inline(n.c)}</em>{:else}<s>{@render inline(n.c)}</s>{/if}{/each}
{/snippet}
{#snippet blocks(list: Block[])}
  {#each list as b, i (i)}
    {#if b.t === "p"}<p>{@render inline(b.c)}</p>
    {:else if b.t === "h"}<p class="h" role="heading" aria-level="4">{@render inline(b.c)}</p>
    {:else if b.t === "code"}<pre>{b.s}</pre>
    {:else if b.t === "quote"}<blockquote>{@render blocks(b.c)}</blockquote>
    {:else if b.t === "hr"}<hr />
    {:else if b.t === "table"}
      <div class="wide"><table>
        <thead><tr>{#each b.rows[0] as c, k (k)}<th>{@render inline(c)}</th>{/each}</tr></thead>
        <tbody>{#each b.rows.slice(1) as r, j (j)}<tr>{#each r as c, k (k)}<td>{@render inline(c)}</td>{/each}</tr>{/each}</tbody>
      </table></div>
    {:else}
      <svelte:element this={b.ordered ? "ol" : "ul"} start={b.ordered ? b.start : undefined}>
        {#each b.items as it, k (k)}
          <li class:task={it.done !== null}>
            {#if it.done !== null}<input type="checkbox" checked={it.done} disabled aria-label={it.done ? "Done" : "Not done"} />{/if}
            <div>{@render blocks(it.c)}</div>
          </li>
        {/each}
      </svelte:element>
    {/if}
  {/each}
{/snippet}

<div class="md">{@render blocks(all)}</div>

<style>
  .md { max-width: 76ch; color: var(--text); font: var(--t-body); line-height: 1.6; overflow-wrap: anywhere; }
  .md :global(:first-child) { margin-top: 0; }
  p { margin: var(--s-2) 0 0; white-space: pre-line; }
  .h { margin-top: var(--s-4); font-weight: 600; }
  ul, ol { margin: var(--s-2) 0 0; padding-left: var(--s-5); }
  li { margin-top: var(--s-1); }
  li.task { display: flex; gap: var(--s-2); margin-left: calc(-1 * var(--s-5)); }
  li.task input { flex: none; margin: 4px 0 0; }
  li > div { min-width: 0; }
  code, pre { font: var(--t-mono); }
  code { padding: 1px var(--s-1); border-radius: var(--r-xs); background: var(--neutral-bg); }
  pre { margin: var(--s-2) 0 0; padding: var(--s-2) var(--s-3); border: 1px solid var(--border); border-radius: var(--r-sm); background: var(--bg); overflow-x: auto; overflow-wrap: normal; tab-size: 4; }
  blockquote { margin: var(--s-2) 0 0; padding-left: var(--s-3); border-left: 2px solid var(--border-2); color: var(--text-2); }
  hr { margin: var(--s-3) 0 0; border: 0; border-top: 1px solid var(--border); }
  a { color: inherit; text-decoration: underline; text-underline-offset: 2px; }
  .wide { margin-top: var(--s-2); overflow-x: auto; }
  table { border-collapse: collapse; }
  th, td { padding: var(--s-1) var(--s-2); border: 1px solid var(--border); text-align: left; vertical-align: top; }
</style>
