<script lang="ts">
  // One text file's changes (U58): unified or side by side, coloured, with
  // unchanged parts folded. The parent makes a new one per file.
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import type { DiffChange, LineSpot } from "../bindings";
  import { foldsWith, hunkOf, rowHas, rowSpot, sameSpot, type Lines } from "./anchor";
  import { buildRows, lines, wordMarks, type Mode, type Row } from "./diff";
  import { escapeHtml, markRange } from "./html";
  import { moveAt, type MoveMark } from "./moves";

  let {
    path,
    oldPath = null,
    before,
    after,
    changes,
    mode,
    fromEnd = false,
    hunks = [],
    oldSide = true,
    spots = [],
    picked = null,
    onpick,
    below,
    moves = [],
    onjump,
  }: {
    path: string;
    oldPath?: string | null;
    before: string;
    after: string;
    changes: readonly DiffChange[];
    mode: Mode;
    /** Start at the last change, for coming back from the next file. */
    fromEnd?: boolean;
    /** Where comments are taken. */
    hunks?: readonly DiffChange[];
    /** The old version is the PR's own, so its lines take comments too. */
    oldSide?: boolean;
    /** Lines with something under them; never folded away. */
    spots?: readonly LineSpot[];
    /** The lines being commented on. */
    picked?: Lines | null;
    onpick?: (l: Lines) => void;
    /** What is shown under a line. */
    below?: Snippet<[LineSpot]>;
    /** Blocks that only moved (U72). */
    moves?: readonly MoveMark[];
    onjump?: (to: NonNullable<MoveMark["to"]>) => void;
  } = $props();

  /** Rows drawn at first; a huge file draws more on request. */
  const PAGE = 1500;

  const oldLines = $derived(lines(before));
  const newLines = $derived(lines(after));
  const marks = $derived(wordMarks(changes, oldLines, newLines));
  let colour = $state.raw<{ old: string[]; new: string[] } | null>(null);
  let open = $state.raw<ReadonlySet<number> | "all">(new Set());
  let cap = $state(PAGE);
  const shownOpen = $derived(open === "all" ? open : new Set([...open, ...foldsWith(changes, spots)]));
  const rows = $derived(buildRows(changes, oldLines.length, mode, shownOpen));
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

  /** Brings a line into view, wherever it is. */
  export async function reveal(s: LineSpot) {
    if (open !== "all") open = new Set([...open, ...foldsWith(changes, [s])]);
    const row = rows.findIndex((r) => rowHas(r, s));
    if (row < 0) return;
    if (row >= cap) cap = row + PAGE;
    await tick();
    el?.querySelector(`[data-i="${row}"]`)?.scrollIntoView({ block: "center" });
  }

  // Choosing lines: press on a line number, drag for several, or shift-click
  // to stretch the last choice. Only inside one stretch GitHub takes.
  const split = $derived(mode === "split");
  const takes = (s: LineSpot | null) => (s && (oldSide || !s.old) ? hunkOf(hunks, s) : -1);
  let from = $state.raw<{ row: number; spot: LineSpot } | null>(null);
  let to = $state.raw<{ row: number; spot: LineSpot } | null>(null);
  let last: { row: number; spot: LineSpot } | null = null;
  const rowOf = (e: Event) => {
    const i = Number((e.target as Element | null)?.closest?.("[data-i]")?.getAttribute("data-i") ?? -1);
    return rows[i] ? i : -1;
  };
  const stretch = (i: number, start: LineSpot) => {
    const spot = rowSpot(rows[i], start.old, split);
    return spot && takes(spot) === takes(start) && takes(spot) >= 0 ? { row: i, spot } : null;
  };
  function down(e: PointerEvent) {
    const no = (e.target as Element | null)?.closest?.("[data-side]");
    const i = rowOf(e);
    if (!onpick || !no || i < 0 || e.button !== 0) return;
    const r = rows[i];
    const spot = rowSpot(r, r.t === "change" && no.getAttribute("data-side") === "old", split);
    if (!spot || takes(spot) < 0) return;
    e.preventDefault();
    const far = e.shiftKey && last ? stretch(i, last.spot) : null;
    from = far ? last : { row: i, spot };
    to = far ?? from;
  }
  function move(e: PointerEvent) {
    if (!from) return;
    const i = rowOf(e);
    if (i >= 0) to = stretch(i, from.spot) ?? to;
  }
  function up() {
    if (!from || !to) return;
    const [a, b] = from.row <= to.row ? [from, to] : [to, from];
    last = from;
    from = to = null;
    onpick?.({ start: a.spot, end: b.spot });
  }
  const chosen = $derived.by((): [number, number] | null => {
    if (from && to) return [Math.min(from.row, to.row), Math.max(from.row, to.row)];
    if (!picked) return null;
    return [rows.findIndex((r) => rowHas(r, picked.start)), rows.findIndex((r) => rowHas(r, picked.end))];
  });
  /** The change the keys are on (else the first), as lines to comment on. */
  export function pickChange() {
    const c = changes[Math.max(at, 0)];
    if (!c || !onpick) return;
    const old = c.new_count === 0;
    const [start, count] = old ? [c.old_start, c.old_count] : [c.new_start, c.new_count];
    const l = { start: { old, line: start + 1 }, end: { old, line: start + count } };
    if (takes(l.start) >= 0 && takes(l.start) === takes(l.end)) onpick(l);
  }
  /** The marks under a row: those whose last line it is. */
  const under = (r: Row) => (below ? spots.filter((s, i) => rowHas(r, s) && spots.findIndex((o) => sameSpot(o, s)) === i) : []);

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

{#snippet no(side: "old" | "new", r: Row, i: number | null, cls: string)}
  {@const can = onpick && takes(rowSpot(r, r.t === "change" && side === "old", split)) >= 0 && (i !== null || !split)}
  <span class="no {cls}" class:can data-side={can ? side : undefined} title={can ? "Comment on this line. Drag for several." : undefined}>{i === null ? "" : i + 1}</span>
{/snippet}
{#snippet movedTag(side: "old" | "new", i: number)}
  {@const m = moveAt(moves, side === "old", i + 1)}
  {#if m?.text && m.start.line === i + 1}
    {#if m.to}
      <button type="button" class="moved" data-testid="moved" title="Go to {m.to.path}:{m.to.spot.line}" onclick={() => onjump?.(m.to!)}>{m.text}</button>
    {:else}<span class="moved" data-testid="moved">{m.text}</span>{/if}
  {/if}
{/snippet}
{#snippet cell(side: "old" | "new", r: Row, i: number | null, changed: boolean)}
  {@render no(side, r, i, changed && i !== null ? (side === "new" ? "add" : "del") : "")}
  {#if i === null}
    <span class="line void"></span>
  {:else}
    <!-- eslint-disable-next-line svelte/no-at-html-tags : escaped by highlight.js or escapeHtml -->
    <span class="line" class:add={changed && side === "new"} class:del={changed && side === "old"} class:same={changed && !!moveAt(moves, side === "old", i + 1)}>{#if changed}{@render movedTag(side, i)}{/if}{@html code(side, i, changed)}{#if changed && noEnd(side, i)}<span class="eof">no newline at end</span>{/if}</span>
  {/if}
{/snippet}

<svelte:window onpointerup={up} onpointercancel={() => (from = to = null)} />
<!-- svelte-ignore a11y_no_static_element_interactions : by keyboard, c comments on the current change -->
<div class="diff {mode}" class:choosing={!!from} bind:this={el} data-testid="text-diff" data-mode={mode} onpointerdown={down} onpointermove={move}>
  {#each rows.slice(0, cap) as r, i (key(r))}
    {#if r.t === "gap"}
      <button type="button" class="gap" data-testid="diff-gap" onclick={() => { if (open !== "all") open = new Set([...open, r.id]); }}>
        Show {r.count} unchanged lines
      </button>
    {:else}
      {@const changed = r.t === "change"}
      <div
        class="row"
        class:at={r.t === "change" && r.change === at}
        class:chosen={chosen && i >= chosen[0] && i <= chosen[1]}
        data-i={i}
        data-testid="diff-row"
        data-change={r.t === "change" && r.first ? r.change : undefined}
      >
        {#if mode === "split"}
          {@render cell("old", r, r.old, changed)}
          {@render cell("new", r, r.new, changed)}
        {:else if r.t === "same"}
          {@render no("old", r, r.old, "")}
          {@render cell("new", r, r.new, false)}
        {:else if r.new === null}
          {@render no("old", r, r.old, "del")}
          {@render no("old", r, null, "del")}
          <span class="line del" class:same={!!moveAt(moves, true, r.old! + 1)}><span class="sr">Removed: </span>{@render movedTag("old", r.old!)}{@html code("old", r.old!, true)}{#if noEnd("old", r.old!)}<span class="eof">no newline at end</span>{/if}</span>
        {:else}
          {@render no("new", r, null, "add")}
          {@render cell("new", r, r.new, true)}
        {/if}
      </div>
      {#each under(r) as s (`${s.old}:${s.line}`)}
        <div class="below">{@render below?.(s)}</div>
      {/each}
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
  /* Moved, not written: it steps back behind what is new. */
  .line.same { background: var(--neutral-bg); }
  .moved { float: right; margin-left: var(--s-2); padding: 0 var(--s-1_5); border: 0; border-radius: var(--r-pill); background: var(--surface); color: var(--text-2); font: var(--t-chip); user-select: none; -webkit-user-select: none; }
  button.moved { cursor: pointer; }
  button.moved:hover { color: var(--primary); }
  .no.can { cursor: pointer; }
  .no.can:hover, .row.chosen .no { background: var(--sel); color: var(--text); }
  .choosing { user-select: none; -webkit-user-select: none; cursor: pointer; }
  .below { padding: var(--s-2) var(--s-3) var(--s-2) 104px; border-block: 1px solid var(--border); background: var(--bg); font: var(--t-body); }
  .split .below { padding-left: 52px; }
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
