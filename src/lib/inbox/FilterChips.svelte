<script lang="ts">
  // U26: the search box and its active filter chips as removable pills. Reads
  // the SearchChips store (chips.ts); removing a pill removes that chip from
  // the query, which the store re-emits, so the pills update in place.
  import { onMount } from "svelte";
  import type { Pill, SearchChips, SearchState } from "../stores/chips";
  import type { QueryStore } from "../stores/query";
  import { applySuggestion, suggest, type SuggestRow } from "../stores/suggest";
  import { chips as chipsOf, parseQuery, tokenize } from "../stores/query";
  import Icon from "../shell/Icon.svelte";
  import Kbd from "../ui/Kbd.svelte";

  let {
    search,
    store,
    rows = [],
    resultCount = null,
    accounts = [],
  }: {
    search: SearchChips;
    store: QueryStore;
    /** The cached PRs; search values are suggested from them. */
    rows?: readonly SuggestRow[];
    /** PRs the current query leaves in the list. */
    resultCount?: number | null;
    /** Signed-in account logins; `account:` is suggested only with two or more. */
    accounts?: readonly string[];
  } = $props();

  let chipState = $state<SearchState>({ open: false, text: "", pills: [] });
  let input: HTMLInputElement | undefined = $state();

  let active = $state(0);
  let dismissed = $state(false);
  const sug = $derived(suggest(chipState.text, rows, accounts));
  const showSug = $derived(chipState.open && !dismissed && sug.items.length > 0);
  $effect(() => {
    void chipState.text;
    active = 0;
    dismissed = false;
  });

  // The token bar: a finished `key:value` word becomes a pill inside the field,
  // and the input keeps only what is still being typed (free words and the
  // word under the cursor). The store's text stays the one source of truth:
  // pills first, then the draft.
  const split = $derived.by(() => {
    const text = chipState.text;
    const endsOpen = /\s$/.test(text);
    const toks = tokenize(text);
    const done: string[] = [];
    const draft: string[] = [];
    toks.forEach((t, i) => {
      const parsed = parseQuery(t.raw);
      const finished = t.key !== null && parsed.invalid.length === 0 && chipsOf(parsed).length > 0 && (i < toks.length - 1 || endsOpen);
      (finished ? done : draft).push(t.raw);
    });
    const typed = draft.join(" ");
    return { done, draft: endsOpen && typed !== "" ? `${typed} ` : typed };
  });
  /** Pills finished and shown in the field; the word still being typed is not one. */
  const fieldPills = $derived(chipState.pills.filter((p) => !inProgress(p.id)));
  function inProgress(id: string): boolean {
    const text = chipState.text;
    if (/\s$/.test(text)) return false;
    const last = tokenize(text).at(-1);
    if (!last || last.key === null) return false;
    return chipsOf(parseQuery(last.raw)).some((c) => `${c.key}:${c.value}` === id);
  }

  // A finished word leaves the input; the DOM value does not follow a prop that
  // did not change, so write it back by hand.
  $effect(() => {
    const d = split.draft;
    if (input && input.value !== d) input.value = d;
  });

  /** Removes a pill. The store rewrites the text without a trailing space, which would turn the last remaining pill back into a word being typed. */
  function removePill(id: string) {
    search.remove(id);
    const t = store.get().text;
    const last = tokenize(t).at(-1);
    if (last && last.key !== null && !/\s$/.test(t) && chipsOf(parseQuery(last.raw)).length > 0) store.setText(`${t} `);
  }

  function onInput(value: string) {
    store.setText([...split.done, value].filter((w) => w !== "").join(" "));
  }

  function pick(insert: string) {
    store.setText(applySuggestion(chipState.text, insert));
    input?.focus();
  }

  function onkey(e: KeyboardEvent) {
    if (showSug && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      const n = sug.items.length;
      active = (active + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
    } else if (showSug && (e.key === "Enter" || e.key === "Tab")) {
      e.preventDefault();
      pick(sug.items[active].insert);
    } else if (e.key === "Backspace" && e.currentTarget instanceof HTMLInputElement && e.currentTarget.value === "" && fieldPills.length > 0) {
      e.preventDefault();
      removePill(fieldPills[fieldPills.length - 1].id);
    } else if (e.key === "Escape") {
      if (showSug) dismissed = true;
      else search.close();
    }
  }


  onMount(() => search.subscribe((s) => (chipState = s)));

  $effect(() => {
    if (chipState.open) input?.focus();
  });
</script>

{#snippet tok(pill: Pill)}
  <span class="pill" data-testid="filter-pill" data-id={pill.id}>
    {#if pill.key === "stale"}<span class="v">{pill.label}</span>{:else}<span class="k">{pill.key}:</span><span class="v">{pill.value}</span>{/if}
    <button type="button" class="remove" data-testid="filter-pill-remove" aria-label={pill.removeLabel} onclick={() => removePill(pill.id)}>
      <span aria-hidden="true">×</span>
    </button>
  </span>
{/snippet}

{#if chipState.open || chipState.pills.length > 0}
  <div class="filters" data-testid="filter-chips">
    {#if chipState.open}
      <div class="box">
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="field" onclick={() => input?.focus()}>
          <span class="mag"><Icon name="search" size={15} /></span>
          {#each fieldPills as pill (pill.id)}
            {@render tok(pill)}
          {/each}
          <input
            bind:this={input}
            role="combobox"
            aria-expanded={showSug}
            aria-controls="search-suggestions"
            aria-autocomplete="list"
            class="search"
            type="search"
            aria-label="Search"
            placeholder={fieldPills.length === 0 ? "Search, or type repo: author: reason:" : ""}
            data-testid="search-input"
            value={split.draft}
            oninput={(e) => onInput(e.currentTarget.value)}
            onkeydown={onkey}
          />
          <Kbd keys="esc" />
        </div>
        {#if showSug}
          <div class="sug" id="search-suggestions" role="listbox" aria-label="Suggestions" data-testid="search-suggestions">
            <div class="sug-h">{sug.heading}</div>
            {#each sug.items as it, i (it.insert)}
              <div
                class="opt"
                role="option"
                tabindex="-1"
                aria-selected={i === active}
                data-testid="search-suggestion"
                onmousedown={(e) => {
                  e.preventDefault();
                  pick(it.insert);
                }}
              >
                <span class="v">{it.label}</span><span class="m">{it.meta}</span>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {:else if chipState.pills.length > 0}
      <ul class="pills" aria-label="Active filters">
        {#each chipState.pills as pill (pill.id)}
          <li class="li">{@render tok(pill)}</li>
        {/each}
      </ul>
    {/if}
    {#if chipState.open && resultCount !== null}
      <span class="count" data-testid="search-count">{resultCount} {resultCount === 1 ? "result" : "results"} · searched locally</span>
    {/if}
  </div>
{/if}

<style>
  .filters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-2);
  }
  .field {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-1_5);
    min-width: 320px;
    min-height: 36px;
    padding: 3px var(--s-2) 3px var(--s-3);
    border: 1px solid var(--needs);
    border-radius: var(--r-md);
    background: var(--surface);
    box-shadow: 0 0 0 3px var(--needs-bg);
    color: var(--muted);
    cursor: text;
  }
  .mag { display: inline-flex; flex: none; }
  .search {
    flex: 1;
    min-width: 80px;
    height: 28px;
    padding: 0;
    border: 0;
    outline: 0;
    background: transparent;
    font: var(--t-mono);
    font-size: 12px;
    color: var(--text);
  }
  .search { appearance: none; -webkit-appearance: none; }
  .search::-webkit-search-cancel-button { display: none; }
  .pills {
    display: contents;
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .li { display: contents; }
  .pill {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 1px;
    height: 24px;
    padding: 0 var(--s-1) 0 var(--s-2);
    border-radius: var(--r-sm);
    background: var(--needs-bg);
    color: var(--needs-fg);
    font: var(--t-mono);
  }
  .pill .v { font-weight: 500; color: var(--text); }
  .remove {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    margin-left: 3px;
    padding: 0;
    border: 0;
    border-radius: var(--r-xs);
    background: none;
    color: inherit;
    cursor: pointer;
  }
  .remove:hover { background: var(--hover); }
  .box {
    position: relative;
  }
  .sug {
    position: absolute;
    z-index: 20;
    top: calc(100% + 4px);
    left: 0;
    min-width: 320px;
    padding: var(--s-1);
    border: 1px solid var(--border);
    border-radius: var(--r-lg);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
  }
  .sug-h {
    padding: 6px 10px 4px;
    font: var(--t-label);
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .opt {
    display: flex;
    justify-content: space-between;
    gap: var(--s-4);
    padding: 6px 10px;
    border-radius: var(--r-md);
    font: var(--t-body);
    cursor: pointer;
  }
  .opt[aria-selected="true"] {
    background: var(--sel);
  }
  .opt .v {
    font-weight: 500;
  }
  .opt .m {
    color: var(--muted);
    font: var(--t-label);
  }
  .count {
    margin-left: auto;
    color: var(--muted);
    font: var(--t-label);
    font-variant-numeric: tabular-nums;
  }
</style>
