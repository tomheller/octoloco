<script lang="ts" generics="T extends VirtualItem">
  // Virtualized list (U4; #72). Rendering only: every number and decision
  // comes from virtual.ts (window, reveal, anchoring, focus-in-view). This
  // file holds the scroll position, calls those functions, and draws the
  // slice they return inside a spacer of the full height. See virtual.ts
  // for the design (headers are items of their own height).
  //
  // Accessibility: role=listbox with aria-activedescendant on the focused
  // option; options carry aria-setsize / aria-posinset over the focusable
  // items, so a screen reader hears "3 of 1000" though only a slice exists.
  // Section headers are presentational (role=none) and skipped in the count.
  //
  // Keys vs ids (see virtual.ts): `focusedKey` names a ROW (unique key, e.g.
  // section + node_id); `selectedId` names a PR (item.id ?? item.key), and
  // every row showing that PR is aria-selected. Duplicate item keys from a
  // caller are renamed by buildModel, so the keyed each never throws.
  //
  // Enter: the listbox handles Enter/Space as "select the focused row" and
  // stops the event there, so a window-level keymap does not also run
  // list.open for the same press. With `keymapEnter` set, the listbox leaves
  // Enter alone and the central keymap owns it (list.open can call
  // selectFocused()); Space still selects. Either way one press, one action.
  import type { Snippet } from "svelte";
  import { untrack } from "svelte";
  import {
    buildModel,
    listboxKey,
    listWindow,
    moveFocusKey,
    onScroll,
    optionId,
    sync,
    type Model,
    type VirtualItem,
  } from "./virtual";

  let {
    items,
    viewportHeight,
    overscan = 4,
    label,
    idPrefix = "vl",
    focusedKey = $bindable(null),
    selectedId = null,
    keymapEnter = false,
    onfocuschange = () => {},
    onselect = () => {},
    row,
  }: {
    items: readonly T[];
    viewportHeight: number;
    overscan?: number;
    label: string;
    idPrefix?: string;
    focusedKey?: string | null;
    /** The selected PR (item.id ?? item.key); every row showing it is selected. */
    selectedId?: string | null;
    /** True when the central keymap owns Enter (list.open): the listbox then ignores Enter. */
    keymapEnter?: boolean;
    onfocuschange?: (key: string | null) => void;
    /** Called with the PR id and the row key that was chosen. */
    onselect?: (id: string, key: string) => void;
    row: Snippet<[T, { focused: boolean; selected: boolean }]>;
  } = $props();

  let el: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let last: { model: Model; focusedKey: string | null } | null = null;

  const model = $derived(buildModel(items, viewportHeight, overscan));
  const win = $derived(listWindow(model, scrollTop));

  function setFocus(key: string | null) {
    if (key === focusedKey) return;
    focusedKey = key;
    onfocuschange(key);
  }

  $effect(() => {
    const m = model;
    const fk = focusedKey;
    const r = sync(last, { model: m, focusedKey: fk, scrollTop: untrack(() => scrollTop) });
    last = { model: m, focusedKey: r.focusedKey };
    scrollTop = r.scrollTop;
    untrack(() => setFocus(r.focusedKey));
  });

  $effect(() => {
    if (el && el.scrollTop !== scrollTop) el.scrollTop = scrollTop;
  });

  function handleScroll() {
    if (!el) return;
    const r = onScroll(model, focusedKey, el.scrollTop);
    scrollTop = r.scrollTop;
    setFocus(r.focusedKey);
  }

  /** Move focus by `delta` focusable rows (j/k later); the focused row is scrolled into view. */
  export function moveFocusBy(delta: number) {
    setFocus(moveFocusKey(model, focusedKey, delta));
  }

  function choose(key: string | null) {
    if (key === null) return;
    const i = model.keys.indexOf(key);
    if (i < 0 || !model.focusable[i]) return;
    setFocus(key);
    onselect(model.ids[i], key);
  }

  /** Select the focused row (for the keymap's list.open when it owns Enter). */
  export function selectFocused() {
    choose(focusedKey);
  }

  function handleKey(e: KeyboardEvent) {
    if (keymapEnter && e.key === "Enter") return;
    const a = listboxKey(e.key, model.setsize);
    if (!a) return;
    e.preventDefault();
    if ("move" in a) moveFocusBy(a.move);
    else {
      e.stopPropagation();
      choose(focusedKey);
    }
  }

  function handleClick(e: MouseEvent) {
    const opt = (e.target as Element | null)?.closest?.("[role=option]");
    choose(opt instanceof HTMLElement ? (opt.dataset.key ?? null) : null);
  }
</script>

<div
  bind:this={el}
  class="viewport"
  role="listbox"
  tabindex="0"
  aria-label={label}
  aria-activedescendant={focusedKey === null ? undefined : optionId(idPrefix, focusedKey)}
  data-testid="virtual-list"
  style:height="{viewportHeight}px"
  onscroll={handleScroll}
  onkeydown={handleKey}
  onclick={handleClick}
>
  <div class="spacer" style:height="{win.totalHeight}px">
    {#each win.rows as r (r.key)}
      {@const item = items[r.index]}
      {@const selected = selectedId !== null && model.ids[r.index] === selectedId}
      {#if model.focusable[r.index]}
        <div
          id={optionId(idPrefix, r.key)}
          class="item"
          class:focused={r.key === focusedKey}
          role="option"
          tabindex="-1"
          aria-selected={selected}
          aria-setsize={model.setsize}
          aria-posinset={model.posinset[r.index]}
          data-key={r.key}
          data-id={model.ids[r.index]}
          data-index={r.index}
          style:top="{r.top}px"
          style:height="{r.height}px"
        >
          {@render row(item, { focused: r.key === focusedKey, selected })}
        </div>
      {:else}
        <div
          class="item header"
          role="none"
          data-key={r.key}
          data-index={r.index}
          style:top="{r.top}px"
          style:height="{r.height}px"
        >
          {@render row(item, { focused: false, selected: false })}
        </div>
      {/if}
    {/each}
  </div>
</div>

<style>
  .viewport {
    position: relative;
    overflow-y: auto;
    overflow-x: hidden;
    background: var(--bg);
    color: var(--text);
    font: var(--t-row);
  }
  .viewport:focus-visible {
    outline: 2px solid var(--needs);
    outline-offset: -2px;
  }
  .spacer {
    position: relative;
  }
  .item {
    position: absolute;
    left: 0;
    right: 0;
    box-sizing: border-box;
    border-radius: var(--r-md);
  }
  .item[aria-selected="true"] {
    background: var(--sel);
  }
  .item.focused {
    box-shadow: inset 0 0 0 2px var(--needs);
  }
  .header {
    font: var(--t-label);
    color: var(--muted);
  }
</style>
