<script lang="ts">
  // Looking beyond the diff (U74): finds text in the whole repo at the PR's
  // head and shows any file of it, next to the changes.
  import "./code.css";
  import { onMount, tick, untrack } from "svelte";
  import type { Api } from "../api";
  import type { FindHit, FindResult, RepoFile } from "../bindings";
  import Icon from "../shell/Icon.svelte";
  import { lines } from "./diff";
  import { escapeHtml } from "./html";
  import { nameAt } from "./names";

  let {
    api,
    prId,
    ask,
    inPr,
    onshow,
    onclose,
  }: {
    api: Pick<Api, "findInRepo" | "repoFile">;
    prId: string;
    /** What to look for; a new object asks anew. */
    ask: { text: string; word: boolean };
    /** Whether the PR changes a file. */
    inPr: (path: string) => boolean;
    /** Shows a line in the changes. */
    onshow: (path: string, line: number) => void;
    onclose: () => void;
  } = $props();

  let text = $state("");
  let word = $state(false);
  let input: HTMLInputElement | undefined = $state();
  let result = $state.raw<{ text: string; found: FindResult } | null>(null);
  let busy = $state(false);
  let failed = $state(false);
  let run = 0;

  let timer: ReturnType<typeof setTimeout> | undefined;
  async function search() {
    clearTimeout(timer);
    const q = text.trim();
    const mine = ++run;
    failed = false;
    file = null;
    if (q.length < 2) {
      result = null;
      busy = false;
      return;
    }
    busy = true;
    const r = await api.findInRepo(prId, q, word);
    if (mine !== run) return;
    busy = false;
    failed = !("ok" in r);
    result = "ok" in r ? { text: q, found: r.ok } : null;
  }
  $effect(() => {
    const a = ask;
    untrack(() => {
      ({ text, word } = a);
      void search();
      if (!a.text) input?.focus();
    });
  });

  /** Hits by file, in the order they came. */
  const groups = $derived.by(() => {
    const by = new Map<string, FindHit[]>();
    for (const h of result?.found.hits ?? []) by.set(h.path, [...(by.get(h.path) ?? []), h]);
    return [...by];
  });

  // One file, in full.
  /** Rows drawn around the line asked for; more on request. */
  const PAGE = 400;
  let file = $state.raw<{ path: string; line: number; body: RepoFile | null; failed: boolean } | null>(null);
  let around = $state(PAGE);
  let colour = $state.raw<string[] | null>(null);
  let view: HTMLElement | undefined = $state();
  let opened = 0;
  async function show(path: string, line: number) {
    const mine = ++opened;
    file = { path, line, body: null, failed: false };
    around = PAGE;
    colour = null;
    const r = await api.repoFile(prId, path);
    if (mine !== opened || !file) return;
    file = { path, line, body: "ok" in r ? r.ok : null, failed: !("ok" in r) };
    await tick();
    view?.querySelector('[aria-current="true"]')?.scrollIntoView?.({ block: "center" });
    if (!("ok" in r) || typeof r.ok !== "object") return;
    const source = r.ok.Text;
    const h = await import("./highlight").catch(() => null);
    if (h && mine === opened) colour = h.highlightLines(source, path);
  }
  const all = $derived(file?.body && typeof file.body === "object" ? lines(file.body.Text) : []);
  const first = $derived(Math.max(0, (file?.line ?? 1) - 1 - around));
  const last = $derived(Math.min(all.length, (file?.line ?? 1) + around));

  onMount(() => () => {
    clearTimeout(timer);
    run++;
    opened++;
  });
</script>

<aside class="find" aria-label="Find in repo" data-testid="find-panel">
  <form onsubmit={(e) => { e.preventDefault(); void search(); }}>
    <input type="search" placeholder="Find in the whole repo" aria-label="Find in the whole repo" bind:value={text} bind:this={input} oninput={() => { clearTimeout(timer); timer = setTimeout(() => void search(), 250); }} onkeydown={(e) => { if (e.key === "Escape" && file) { e.preventDefault(); file = null; } }} />
    <label><input type="checkbox" bind:checked={word} onchange={() => void search()} />Whole word</label>
    <button type="button" class="btn sm" aria-label="Close search" onclick={onclose}><Icon name="x" size={14} /></button>
  </form>

  {#if file}
    {@const f = file}
    <div class="bar">
      {#if result}<button type="button" class="btn sm" data-testid="find-back" onclick={() => { file = null; }}>Back to results</button>{/if}
      <span class="path" title={f.path}>{f.path}</span>
      {#if inPr(f.path)}<button type="button" class="btn sm" data-testid="find-in-diff" onclick={() => onshow(f.path, f.line)}>Show in the changes</button>{/if}
    </div>
    <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events : the search box does the same -->
    <div class="view hl" data-testid="find-file" bind:this={view} onclick={(e) => { if (!(e.ctrlKey || e.metaKey)) return; const w = nameAt(e.clientX, e.clientY); if (w) { [text, word] = [w, true]; void search(); } }}>
      {#if f.failed}<p role="alert">This file could not be read.</p>
      {:else if !f.body}<p role="status">Reading the file…</p>
      {:else if f.body === "Binary"}<p>A binary file. There is no text to show.</p>
      {:else if f.body === "TooLarge"}<p>This file is too large to show here.</p>
      {:else}
        {#if first > 0}<button type="button" class="more" onclick={() => (around += PAGE * 5)}>Show the {first.toLocaleString()} lines above</button>{/if}
        {#each { length: last - first }, k}
          {@const i = first + k}
          <!-- eslint-disable-next-line svelte/no-at-html-tags : escaped by highlight.js or escapeHtml -->
          <div class="row" aria-current={i + 1 === f.line}><span class="no">{i + 1}</span><span class="line">{@html colour?.[i] ?? escapeHtml(all[i])}</span></div>
        {/each}
        {#if last < all.length}<button type="button" class="more" onclick={() => (around += PAGE * 5)}>Show the {(all.length - last).toLocaleString()} lines below</button>{/if}
      {/if}
    </div>
  {:else}
    <div class="list">
      {#if busy}<p role="status">Searching…</p>
      {:else if failed}<p role="alert">The search did not work. Try other words.</p>
      {:else if !result}<p>Type two letters or more. In the changes, Ctrl or Cmd and a click on a name finds it.</p>
      {:else}
        {@const r = result.found}
        {#if !r.hits.length && !r.files.length}<p data-testid="find-none">Nothing in this repo has “{result.text}”.</p>{/if}
        {#if r.files.length}
          <h3>Files</h3>
          <ul>
            {#each r.files as p (p)}<li><button type="button" class="hit" data-testid="find-name" onclick={() => void show(p, 1)}><span class="path">{p}</span></button></li>{/each}
          </ul>
        {/if}
        {#each groups as [p, hits] (p)}
          <h3><span class="path" title={p}>{p}</span>{#if inPr(p)}<span class="tag">In this PR</span>{/if}</h3>
          <ul>
            {#each hits as h (h.line)}
              <li><button type="button" class="hit" data-testid="find-hit" onclick={() => void show(p, h.line)}><span class="no">{h.line}</span><code>{h.text}</code>{#if h.defines}<span class="tag">Defined here</span>{/if}</button></li>
            {/each}
          </ul>
        {/each}
        {#if r.more}<p>There is more. Use a longer text to narrow it down.</p>{/if}
      {/if}
    </div>
  {/if}
</aside>

<style>
  .find { display: flex; flex-direction: column; min-width: 0; min-height: 0; border-left: 1px solid var(--border); background: var(--surface); }
  form, .bar { display: flex; align-items: center; gap: var(--s-2); padding: var(--s-2) var(--s-3); border-bottom: 1px solid var(--border); }
  input[type="search"] { flex: 1; min-width: 80px; height: 28px; padding: 0 var(--s-2); border: 1px solid var(--border-2); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  label { display: inline-flex; align-items: center; gap: var(--s-1); white-space: nowrap; color: var(--text-2); }
  .bar .path { flex: 1; }
  .path { min-width: 0; font: var(--t-mono); overflow-wrap: anywhere; }
  .list, .view { flex: 1; min-height: 0; overflow: auto; padding: var(--s-2) 0; }
  p { margin: 0; padding: var(--s-2) var(--s-3); color: var(--muted); }
  h3 { display: flex; align-items: center; gap: var(--s-2); margin: 0; padding: var(--s-2) var(--s-3) var(--s-1); font: var(--t-chip); color: var(--text-2); }
  ul { margin: 0; padding: 0; list-style: none; }
  .hit { display: flex; align-items: baseline; gap: var(--s-2); width: 100%; padding: 2px var(--s-3); border: 0; background: none; color: var(--text); text-align: left; cursor: pointer; }
  .hit:hover { background: var(--hover); }
  .hit code { flex: 1; min-width: 0; overflow: hidden; font: var(--t-mono); text-overflow: ellipsis; white-space: nowrap; }
  .no { flex: none; width: 44px; color: var(--muted); font: var(--t-mono); text-align: right; font-variant-numeric: tabular-nums; user-select: none; -webkit-user-select: none; }
  .tag { flex: none; padding: 0 var(--s-1_5); border-radius: var(--r-pill); background: var(--neutral-bg); color: var(--neutral-fg); font: var(--t-chip); }
  .row { display: flex; gap: var(--s-2); font: var(--t-mono); font-size: 12px; line-height: 1.6; content-visibility: auto; contain-intrinsic-height: auto 19px; }
  .row[aria-current="true"] { background: var(--sel); }
  .line { flex: 1; min-width: 0; padding-right: var(--s-2); white-space: pre-wrap; overflow-wrap: anywhere; tab-size: 4; min-height: 1.6em; }
  .more { width: 100%; padding: var(--s-1) var(--s-3); border: 0; background: var(--bg); color: var(--muted); font: var(--t-mono); text-align: left; cursor: pointer; }
</style>
