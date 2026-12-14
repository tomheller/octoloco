<script lang="ts">
  // U26: the search box and its active filter chips as removable pills. Reads
  // the SearchChips store (chips.ts); removing a pill removes that chip from
  // the query, which the store re-emits, so the pills update in place.
  import { onMount } from "svelte";
  import type { SearchChips, SearchState } from "../stores/chips";
  import type { QueryStore } from "../stores/query";
  import { applySuggestion, suggest, type SuggestRow } from "../stores/suggest";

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

{#if chipState.open || chipState.pills.length > 0}
  <div class="filters" data-testid="filter-chips">
    {#if chipState.open}
      <div class="box">
      <input
        bind:this={input}
        role="combobox"
        aria-expanded={showSug}
        aria-controls="search-suggestions"
        aria-autocomplete="list"
        class="search"
        type="search"
        aria-label="Search"
        data-testid="search-input"
        value={chipState.text}
        oninput={(e) => store.setText(e.currentTarget.value)}
        onkeydown={onkey}
      />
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
    {/if}
    {#if chipState.pills.length > 0}
      <ul class="pills" aria-label="Active filters">
        {#each chipState.pills as pill (pill.id)}
          <li class="pill" data-testid="filter-pill" data-id={pill.id}>
            <span class="label">{pill.label}</span>
            <button
              type="button"
              class="remove"
              data-testid="filter-pill-remove"
              aria-label={pill.removeLabel}
              onclick={() => search.remove(pill.id)}
            >
              <span aria-hidden="true">×</span>
            </button>
          </li>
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
  .search {
    min-width: 240px;
    height: 30px;
    padding: 0 var(--s-3);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    font: var(--t-body);
    color: var(--text);
  }
  .pills {
    display: contents;
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: var(--s-1);
    height: 26px;
    padding: 0 var(--s-2) 0 var(--s-3);
    border: 1px solid var(--border-2);
    border-radius: var(--r-pill);
    background: var(--surface);
    font: var(--t-chip);
    color: var(--text-2);
  }
  .pill:hover {
    background: var(--hover);
  }
  .label {
    font-weight: 600;
    color: var(--text);
  }
  .remove {
    display: inline-flex;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }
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
