<script lang="ts">
  // One text file's changes (U58): unified or side by side, coloured, with
  // unchanged parts folded. The parent makes a new one per file.
  import { onMount, tick, untrack } from "svelte";
  import type { DiffChange } from "../bindings";
  import { buildRows, lines, wordMarks, type Mode, type Row } from "./diff";
  import { escapeHtml, markRange } from "./html";

  let {
    path,
    oldPath = null,
    before,
    after,
    changes,
    mode,
    fromEnd = false,
  }: {
    path: string;
    oldPath?: string | null;
    before: string;
    after: string;
    changes: readonly DiffChange[];
    mode: Mode;
    /** Start at the last change, for coming back from the next file. */
    fromEnd?: boolean;
  } = $props();

  /** Rows drawn at first; a huge file draws more on request. */
  const PAGE = 1500;

  const oldLines = $derived(lines(before));
  const newLines = $derived(lines(after));
  const marks = $derived(wordMarks(changes, oldLines, newLines));
  let colour = $state.raw<{ old: string[]; new: string[] } | null>(null);
  let open = $state.raw<ReadonlySet<number> | "all">(new Set());
  let cap = $state(PAGE);
  const rows = $derived(buildRows(changes, oldLines.length, mode, open));
  /** The change the keys are on. */
  let at = $state(-1);
  let el: HTMLElement | undefined = $state();

  $effect(() => {
    const [a, b, p, q] = [before, after, oldPath ?? path, path];
    let live = true;
    import("./highlight")
      .then((h) => {
        if (live) colour = { old: h.highlightLines(a, p), new: h.highlightLines(b, q) };
      })
      .catch(() => {
        // plain text stays readable
      });
    return () => {
      live = false;
    };
  });

  async function goTo(i: number) {
    at = i;
    const row = rows.findIndex((r) => r.t === "change" && r.change === i);
    if (row >= cap) cap = row + PAGE;
    await tick();
    el?.querySelector(`[data-change="${i}"]`)?.scrollIntoView({ block: "center" });
  }
  /** Goes to the next or previous change; false when there is none. */
  export function step(delta: 1 | -1): boolean {
    const next = at + delta;
    if (next < 0 || next >= changes.length) return false;
    void goTo(next);
    return true;
  }
  export function toggleAll() {
    open = open === "all" ? new Set() : "all";
  }
  onMount(() => {
    if (untrack(() => fromEnd) && changes.length) void goTo(changes.length - 1);
  });

  const code = (side: "old" | "new", i: number, changed: boolean) => {
    const html = colour?.[side][i] ?? escapeHtml((side === "old" ? oldLines : newLines)[i] ?? "");
    const m = changed ? marks[side].get(i) : undefined;
    return m ? markRange(html, m[0], m[1]) : html;
  };
  const noEnd = (side: "old" | "new", i: number) => {
    const [text, all] = side === "old" ? [before, oldLines] : [after, newLines];
    return i === all.length - 1 && !text.endsWith("\n");
  };
  const key = (r: Row) => (r.t === "gap" ? `g${r.id}` : `${r.old ?? ""}:${r.new ?? ""}`);
</script>

{#snippet cell(side: "old" | "new", i: number | null, changed: boolean)}
  <span class="no" class:add={changed && side === "new" && i !== null} class:del={changed && side === "old" && i !== null}>{i === null ? "" : i + 1}</span>
  {#if i === null}
    <span class="line void"></span>
  {:else}
    <!-- eslint-disable-next-line svelte/no-at-html-tags : escaped by highlight.js or escapeHtml -->
    <span class="line" class:add={changed && side === "new"} class:del={changed && side === "old"}>{@html code(side, i, changed)}{#if changed && noEnd(side, i)}<span class="eof">no newline at end</span>{/if}</span>
  {/if}
{/snippet}

<div class="diff {mode}" bind:this={el} data-testid="text-diff" data-mode={mode}>
  {#each rows.slice(0, cap) as r (key(r))}
    {#if r.t === "gap"}
      <button type="button" class="gap" data-testid="diff-gap" onclick={() => { if (open !== "all") open = new Set([...open, r.id]); }}>
        Show {r.count} unchanged lines
      </button>
    {:else}
      {@const changed = r.t === "change"}
      <div
        class="row"
        class:at={r.t === "change" && r.change === at}
        data-testid="diff-row"
        data-change={r.t === "change" && r.first ? r.change : undefined}
      >
        {#if mode === "split"}
          {@render cell("old", r.old, changed)}
          {@render cell("new", r.new, changed)}
        {:else if r.t === "same"}
          <span class="no">{r.old + 1}</span>
          {@render cell("new", r.new, false)}
        {:else if r.new === null}
          <span class="no del">{r.old! + 1}</span>
          <span class="no del"></span>
          <span class="line del"><span class="sr">Removed: </span>{@html code("old", r.old!, true)}{#if noEnd("old", r.old!)}<span class="eof">no newline at end</span>{/if}</span>
        {:else}
          <span class="no add"></span>
          {@render cell("new", r.new, true)}
        {/if}
      </div>
    {/if}
  {/each}
  {#if rows.length > cap}
    <button type="button" class="gap" data-testid="diff-more" onclick={() => (cap += PAGE * 4)}>Show more ({(rows.length - cap).toLocaleString()} rows left)</button>
  {/if}
</div>

<style>
  .diff { font: var(--t-mono); font-size: 12px; line-height: 1.6; padding-bottom: 40vh; }
  .row { display: grid; content-visibility: auto; contain-intrinsic-height: auto 19px; }
  .unified .row { grid-template-columns: 52px 52px minmax(0, 1fr); }
  .split .row { grid-template-columns: 52px minmax(0, 1fr) 52px minmax(0, 1fr); }
  .no {
    padding-right: var(--s-2);
    color: var(--muted);
    text-align: right;
    font-variant-numeric: tabular-nums;
    user-select: none;
    -webkit-user-select: none;
  }
  .row.at .no:first-child { box-shadow: inset 3px 0 0 var(--needs); }
  .line { padding: 0 var(--s-2); white-space: pre-wrap; overflow-wrap: anywhere; tab-size: 4; min-height: 1.6em; }
  .add { background: var(--ok-bg); }
  .del { background: var(--fail-bg); }
  .no.add { color: var(--ok-fg); }
  .no.del { color: var(--fail-fg); }
  .void { background: var(--hover); }
  .line :global(mark) { color: inherit; border-radius: 2px; }
  .line.add :global(mark) { background: var(--ok-mark); }
  .line.del :global(mark) { background: var(--fail-mark); }
  .eof { margin-left: var(--s-2); color: var(--muted); font-style: italic; user-select: none; -webkit-user-select: none; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); user-select: none; -webkit-user-select: none; }
  .gap {
    display: block;
    width: 100%;
    padding: var(--s-1) var(--s-3);
    border: 0;
    border-block: 1px solid var(--border);
    background: var(--bg);
    color: var(--muted);
    font: var(--t-mono);
    text-align: left;
    cursor: pointer;
  }
  .gap:hover { background: var(--hover); color: var(--text); }
  .line :global(.hljs-comment), .line :global(.hljs-quote), .line :global(.hljs-meta) { color: var(--muted); }
  .line :global(.hljs-keyword), .line :global(.hljs-selector-tag), .line :global(.hljs-name), .line :global(.hljs-tag .hljs-name) { color: var(--bot-fg); }
  .line :global(.hljs-string), .line :global(.hljs-regexp), .line :global(.hljs-addition) { color: var(--ok-fg); }
  .line :global(.hljs-number), .line :global(.hljs-literal), .line :global(.hljs-symbol), .line :global(.hljs-variable) { color: var(--attn-fg); }
  .line :global(.hljs-title), .line :global(.hljs-section), .line :global(.hljs-attr), .line :global(.hljs-attribute) { color: var(--needs); }
  .line :global(.hljs-type), .line :global(.hljs-built_in), .line :global(.hljs-selector-class) { color: var(--wait-fg); }
  .line :global(.hljs-deletion) { color: var(--fail-fg); }
</style>
