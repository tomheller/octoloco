<script lang="ts">
  // U26: the search box and its active filter chips as removable pills. Reads
  // the SearchChips store (chips.ts); removing a pill removes that chip from
  // the query, which the store re-emits, so the pills update in place.
  import { onMount } from "svelte";
  import type { SearchChips, SearchState } from "../stores/chips";
  import type { QueryStore } from "../stores/query";

  let { search, store }: { search: SearchChips; store: QueryStore } = $props();

  let chipState = $state<SearchState>({ open: false, text: "", pills: [] });
  let input: HTMLInputElement | undefined = $state();

  onMount(() => search.subscribe((s) => (chipState = s)));

  $effect(() => {
    if (chipState.open) input?.focus();
  });
</script>

{#if chipState.open || chipState.pills.length > 0}
  <div class="filters" data-testid="filter-chips">
    {#if chipState.open}
      <input
        bind:this={input}
        class="search"
        type="search"
        aria-label="Search"
        data-testid="search-input"
        value={chipState.text}
        oninput={(e) => store.setText(e.currentTarget.value)}
        onkeydown={(e) => {
          if (e.key === "Escape") search.close();
        }}
      />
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
</style>
