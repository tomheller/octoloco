<script lang="ts">
  // N9: the tray popover's screen. The popover window loads index.html?view=tray
  // and Root mounts this: the Needs-me count and the top five Needs-me PRs from
  // tray_popover_view, and Open inbox, which brings the main window forward.
  import { onMount } from "svelte";
  import type { Api } from "../api";
  import type { TrayPopoverView_Serialize } from "../bindings";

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
    <h1 data-testid="tray-count">{view.needs_me} need{view.needs_me === 1 ? "s" : ""} you</h1>
    <ul data-testid="tray-rows">
      {#each view.rows as r (r.node_id)}
        <li data-node={r.node_id}>
          <span class="title">{r.title}</span>
          <span class="meta">{r.repo_full_name} #{r.number}</span>
        </li>
      {/each}
    </ul>
  {:else if failed}
    <p role="alert">Could not load your inbox.</p>
  {/if}
  <button type="button" onclick={() => void focusMain()}>Open inbox</button>
</main>

<style>
  .tray { padding: var(--s-2); color: var(--text); background: var(--surface); font: var(--t-body); }
  h1 { margin: 0 0 var(--s-2); font: var(--t-body); font-weight: 600; }
  ul { list-style: none; margin: 0 0 var(--s-2); padding: 0; }
  li { display: flex; flex-direction: column; padding: var(--s-1) 0; }
  .meta { color: var(--text-2); font: var(--t-label); }
</style>
