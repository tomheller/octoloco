<script lang="ts">
  // Command palette (U30). Cmd or Ctrl K (the keymap's palette.open binding)
  // opens it; typing filters PRs by title, repo, number and author, and repo:, org:,
  // label: and author: tokens narrow by that field; ArrowUp and
  // ArrowDown move the selection and Enter opens the selected PR. A second
  // mode, started by typing ">" first, lists inbox actions and Enter runs the
  // chosen one on the selected PR. Presentation plus a small filter; the
  // callers own what "open" and each action do.
  import type { InboxRow } from "../bindings";
  import type { Keymap } from "../keyboard/keymap";
  import { openOverlay } from "../keyboard/overlayFocus";

  export interface PaletteAction {
    id: string;
    label: string;
    run: (row: InboxRow) => void;
  }

  let {
    rows,
    keymap,
    actions = [],
    onopen = () => {},
    onclose = () => {},
  }: {
    rows: InboxRow[];
    keymap?: Keymap;
    actions?: PaletteAction[];
    /** Called with the PR the user chose (Enter or click). */
    onopen?: (row: InboxRow) => void;
    onclose?: () => void;
  } = $props();

  let open = $state(false);
  let query = $state("");
  let cursor = $state(0);
  let dialog: HTMLElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();

  const actionMode = $derived(query.startsWith(">"));
  const needle = $derived((actionMode ? query.slice(1) : query).trim().toLowerCase());

  // Filter tokens (U39): repo:, org:, label: and author: narrow by that field;
  // every other word matches the title, repo, number or author as before.
  // The row binding carries no labels yet, so label: reads an optional
  // `labels` array and matches nothing when a row has none.
  const FILTER = /^(repo|org|label|author):(.*)$/;
  function field(r: InboxRow, key: string): string[] {
    switch (key) {
      case "repo": return [r.repo_full_name];
      case "org": return [r.repo_full_name.split("/")[0]];
      case "author": return [r.author_login ?? ""];
      default: return (r as InboxRow & { labels?: string[] }).labels ?? [];
    }
  }
  function matchesRow(r: InboxRow, text: string): boolean {
    const hay = `${r.title} ${r.repo_full_name} #${r.number} ${r.author_login ?? ""}`.toLowerCase();
    return text.split(/\s+/).filter(Boolean).every((w) => {
      const m = FILTER.exec(w);
      if (!m) return hay.includes(w);
      const [, key, value] = m;
      if (value === "") return true;
      return field(r, key).some((v) => v.toLowerCase() === value);
    });
  }
  const matches = $derived(rows.filter((r) => !actionMode && matchesRow(r, needle)));
  const actionMatches = $derived(actionMode ? actions.filter((a) => a.label.toLowerCase().includes(needle)) : []);
  const count = $derived(actionMode ? actionMatches.length : matches.length);
  // The PR an action runs on: the one the cursor was on in the filtered PR
  // list. Only tracked in PR mode, so typing ">" keeps the last selection.
  let target: InboxRow | undefined = $state();
  $effect(() => {
    if (!actionMode) target = matches[cursor];
  });

  $effect(() => {
    if (!keymap) return;
    return keymap.register("palette.open", () => show());
  });

  $effect(() => {
    if (open && dialog) {
      const release = openOverlay(dialog, close);
      input?.focus();
      return release;
    }
  });

  $effect(() => {
    // Keep the cursor in range as the list shrinks.
    if (cursor >= count) cursor = Math.max(0, count - 1);
  });

  export function show() {
    query = "";
    cursor = 0;
    open = true;
  }

  function close() {
    if (!open) return;
    open = false;
    onclose();
  }

  function choose(i: number) {
    if (actionMode) {
      const a = actionMatches[i];
      if (!a || !target) return;
      close();
      a.run(target);
      return;
    }
    const r = matches[i];
    if (!r) return;
    close();
    onopen(r);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      cursor = count === 0 ? 0 : (cursor + 1) % count;
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      cursor = count === 0 ? 0 : (cursor - 1 + count) % count;
    } else if (e.key === "Enter") {
      e.preventDefault();
      choose(cursor);
    }
  }
</script>

{#if open}
  <div class="scrim" role="presentation" onclick={close}></div>
  <div class="palette" role="dialog" aria-modal="true" aria-label="Command palette" tabindex="-1" bind:this={dialog}>
    <input
      type="text"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-label={actionMode ? "Run an action" : "Search pull requests"}
      placeholder="Search PRs, or type > for actions"
      autocomplete="off"
      bind:this={input}
      bind:value={query}
      {onkeydown}
      oninput={() => (cursor = 0)}
      data-testid="palette-input"
    />
    <ul id="palette-list" role="listbox" data-testid="palette-list">
      {#if actionMode}
        {#each actionMatches as a, i (a.id)}
          <li role="option" aria-selected={i === cursor} class:active={i === cursor} data-action={a.id}>
            <button type="button" tabindex="-1" onclick={() => choose(i)}>{a.label}</button>
          </li>
        {/each}
      {:else}
        {#each matches as r, i (r.node_id)}
          <li role="option" aria-selected={i === cursor} class:active={i === cursor} data-node={r.node_id}>
            <button type="button" tabindex="-1" onclick={() => choose(i)}>
              <span class="title">{r.title}</span>
              <span class="meta">{r.repo_full_name} #{r.number}</span>
            </button>
          </li>
        {/each}
      {/if}
      {#if count === 0}<li class="empty" data-testid="palette-empty">No matches</li>{/if}
    </ul>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; background: var(--overlay); }
  .palette { position: fixed; top: 20%; left: 50%; transform: translateX(-50%); width: min(560px, calc(100vw - 32px)); background: var(--surface); color: var(--text); border: 1px solid var(--border); border-radius: var(--r-sm); padding: var(--s-2); }
  input { width: 100%; box-sizing: border-box; padding: var(--s-2); border: 1px solid var(--border); border-radius: var(--r-sm); background: var(--surface); color: var(--text); font: var(--t-body); }
  ul { list-style: none; margin: var(--s-2) 0 0; padding: 0; max-height: 50vh; overflow-y: auto; }
  li button { display: flex; justify-content: space-between; gap: var(--s-2); width: 100%; text-align: left; border: 0; background: transparent; color: inherit; padding: var(--s-1) var(--s-2); font: var(--t-body); cursor: pointer; }
  li.active button { background: var(--border); }
  .meta { color: var(--text-2); font: var(--t-label); }
  .empty { padding: var(--s-1) var(--s-2); color: var(--text-2); font: var(--t-body); }
</style>
