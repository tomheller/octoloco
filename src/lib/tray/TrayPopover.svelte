<script lang="ts">
  // N9: the tray popover's screen. The popover window loads index.html?view=tray
  // and Root mounts this: the Needs-me count and the top five Needs-me PRs from
  // tray_popover_view, and Open inbox, which brings the main window forward.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { TrayPopoverView_Serialize } from "../bindings";
  import Icon from "../shell/Icon.svelte";
  import Kbd from "../ui/Kbd.svelte";
  import { reasonChip } from "../inbox/viewModel";

  let {
    api,
    focusMain,
  }: {
    api: Pick<Api, "trayPopoverView">;
    /** Shows and focuses the main window. */
    focusMain: () => void | Promise<void>;
  } = $props();

  let view = $state<TrayPopoverView_Serialize | null>(null);
  let failed = $state(false);

  async function load() {
    const r = await api.trayPopoverView();
    if ("ok" in r) {
      view = r.ok;
      failed = false;
    } else {
      failed = true;
    }
  }

  onMount(() => {
    void load();
    // The popover stays alive while hidden; re-read when it is shown again.
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  });
</script>

<main class="tray" aria-label="Needs me">
  {#if view}
    <header>
      <h1 data-testid="tray-count"><span class="n">{view.needs_me}</span> <span class="l">need{view.needs_me === 1 ? "s" : ""} you</span></h1>
    </header>
    <ul data-testid="tray-rows">
      {#each view.rows as r (r.node_id)}
        {@const c = reasonChip(r.reason)}
        <li data-node={r.node_id}>
          <span class="glyph" style="background: var({c.bgToken}); color: var({c.fgToken})" title={c.label}><Icon name={c.icon} size={15} /></span>
          <span class="body">
            <span class="why" style="color: var({c.fgToken})">{c.label}</span>
            <span class="title">{r.title}</span>
            <span class="meta">{r.repo_full_name} #{r.number}</span>
          </span>
        </li>
      {/each}
    </ul>
    {#if view.needs_me > view.rows.length}
      <p class="more">+ {view.needs_me - view.rows.length} more in the inbox</p>
    {/if}
  {:else if failed}
    <p role="alert" class="fail">Could not load your inbox.</p>
  {/if}
  <footer>
    <button type="button" class="open" onclick={() => void focusMain()}>Open inbox <span aria-hidden="true"><Kbd keys="⌘⇧O" /></span></button>
  </footer>
</main>

<style>
  .tray { color: var(--text); background: var(--surface); font: var(--t-body); }
  header { padding: 14px 16px 12px; border-bottom: 1px solid var(--border); }
  h1 { margin: 0; display: flex; align-items: baseline; gap: var(--s-2); }
  .n { font: var(--t-count); font-size: 32px; line-height: 1; letter-spacing: -0.02em; }
  .l { font: var(--t-body); color: var(--text-2); }
  ul { list-style: none; margin: 0; padding: 6px; }
  li { display: flex; align-items: flex-start; gap: 10px; padding: 9px 10px; border-radius: var(--r-md); }
  li:hover { background: var(--hover); }
  .glyph { flex: 0 0 26px; width: 26px; height: 26px; border-radius: var(--r-sm); display: inline-flex; align-items: center; justify-content: center; }
  .body { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .why { font-size: 12px; font-weight: 600; }
  .title { font-size: 13px; font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .meta { font-family: var(--font-mono); font-size: 11px; color: var(--muted); }
  .more { margin: 0; padding: 2px 16px 10px; font-size: 12px; color: var(--muted); }
  .fail { margin: 0; padding: var(--s-3) var(--s-4); color: var(--fail-fg); }
  footer { padding: 10px 12px; border-top: 1px solid var(--border); }
  .open { width: 100%; height: 32px; display: inline-flex; align-items: center; justify-content: center; gap: 8px; border: 0; border-radius: var(--r-md); background: var(--primary); color: var(--on-primary); font-size: 12.5px; font-weight: 600; cursor: pointer; }
  .open :global(kbd) { background: transparent; border: 0; color: inherit; opacity: 0.85; }
</style>
