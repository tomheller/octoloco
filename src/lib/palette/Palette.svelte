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
  import Icon from "../shell/Icon.svelte";
  import Kbd from "../ui/Kbd.svelte";
  import { reasonChip } from "../inbox/viewModel";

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
  // label: reads the row's own labels (a row without any matches nothing).
  const FILTER = /^(repo|org|label|author):(.*)$/;
  function field(r: InboxRow, key: string): string[] {
    switch (key) {
      case "repo": return [r.repo_full_name];
      case "org": return [r.repo_full_name.split("/")[0]];
      case "author": return [r.author_login ?? ""];
      default: return r.labels ?? [];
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
    <div class="search">
    <Icon name={actionMode ? "command" : "search"} size={16} />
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
    <span class="scope">{actionMode ? "Actions" : "PRs · type > for actions"}</span>
    </div>
    <ul id="palette-list" role="listbox" data-testid="palette-list">
      {#if actionMode}
        {#each actionMatches as a, i (a.id)}
          <li role="option" aria-selected={i === cursor} class:active={i === cursor} data-action={a.id}>
            <button type="button" tabindex="-1" onclick={() => choose(i)}><span class="ic"><Icon name="command" size={14} /></span><span class="title">{a.label}</span></button>
          </li>
        {/each}
      {:else}
        {#each matches as r, i (r.node_id)}
          {@const chip = reasonChip(r.reason)}
          <li role="option" aria-selected={i === cursor} class:active={i === cursor} data-node={r.node_id}>
            <button type="button" tabindex="-1" onclick={() => choose(i)}>
              <span class="two"><span class="title">{r.title}</span><span class="meta">{r.repo_full_name}#{r.number}</span></span>
              <span class="rchip" style:background="var({chip.bgToken})" style:color="var({chip.fgToken})"><Icon name={chip.icon} size={12} />{chip.label}</span>
            </button>
          </li>
        {/each}
      {/if}
      {#if count === 0}<li class="empty" data-testid="palette-empty">No matches</li>{/if}
    </ul>
    <div class="foot">
      <span><Kbd keys="↑↓" /> move</span><span><Kbd keys="↵" /> open</span><span><Kbd keys=">" /> actions</span><span><Kbd keys="esc" /> close</span>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; background: var(--overlay); z-index: 60; }
  .palette {
    position: fixed;
    z-index: 61;
    top: 12%;
    left: 50%;
    transform: translateX(-50%);
    width: min(680px, calc(100vw - 32px));
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: var(--r-2xl);
    box-shadow: var(--shadow-dialog);
    overflow: hidden;
    animation: pal-in var(--dur-base) var(--ease-out);
  }
  @keyframes pal-in { from { opacity: 0; transform: translateX(-50%) translateY(-6px); } }
  .search { display: flex; align-items: center; gap: var(--s-3); padding: 0 var(--s-4); height: 60px; border-bottom: 1px solid var(--border); color: var(--muted); }
  input { flex: 1; min-width: 0; height: 100%; border: 0; outline: 0; background: transparent; color: var(--text); font: var(--t-heading); font-size: 17px; font-weight: 500; letter-spacing: -0.01em; }
  .scope { color: var(--muted); font: var(--t-chip); font-weight: 400; white-space: nowrap; }
  ul { list-style: none; margin: 0; padding: var(--s-2); max-height: 50vh; overflow-y: auto; }
  li button { display: flex; align-items: center; gap: var(--s-3); width: 100%; text-align: left; border: 0; border-radius: var(--r-lg); background: transparent; color: inherit; padding: var(--s-2) var(--s-3); min-height: 52px; font: var(--t-body); cursor: pointer; }
  li.active button { background: var(--needs-bg); }
  .ic { flex: none; width: 24px; height: 24px; display: inline-flex; align-items: center; justify-content: center; border-radius: var(--r-sm); background: var(--neutral-bg); color: var(--neutral-fg); }
  .title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .two { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .two .title { flex: none; }
  .meta { color: var(--muted); font: var(--t-mono); white-space: nowrap; }
  .rchip { flex: none; display: inline-flex; align-items: center; gap: var(--s-1); height: 22px; padding: 0 var(--s-2) 0 var(--s-1_5); border-radius: var(--r-sm); font: var(--t-chip); font-weight: 500; white-space: nowrap; }
  .empty { padding: var(--s-3); color: var(--muted); font: var(--t-body); }
  .foot { display: flex; gap: var(--s-4); padding: var(--s-2) var(--s-4); border-top: 1px solid var(--border); background: var(--rail); color: var(--muted); font: var(--t-chip); font-weight: 400; }
  .foot span { display: inline-flex; align-items: center; gap: var(--s-1_5); }
</style>
