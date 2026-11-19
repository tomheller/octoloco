<script lang="ts">
  // Keyboard help overlay (U5). Presentation only: it renders the rows it is
  // given, which come from helpRows(table) in keymap.ts, the same table that
  // drives dispatch. There is no list of shortcuts in this file.
  import type { HelpRow } from "./keymap";

  let { rows, onclose = () => {} }: { rows: HelpRow[]; onclose?: () => void } = $props();
</script>

<div class="scrim" role="presentation" onclick={onclose}></div>
<div class="help" role="dialog" aria-modal="true" aria-labelledby="keymap-help-title">
  <h2 id="keymap-help-title">Keyboard shortcuts</h2>
  <ul data-testid="keymap-help-rows">
    {#each rows as row (row.id)}
      <li data-binding={row.id}>
        <span class="desc">{row.description}</span>
        <span class="keys">
          {#each row.keys as k, i (i)}<kbd>{k}</kbd>{/each}
        </span>
      </li>
    {/each}
  </ul>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    background: var(--overlay);
  }
  .help {
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    min-width: 320px;
    padding: var(--s-5) var(--s-6);
    border-radius: var(--r-2xl);
    background: var(--surface);
    box-shadow: var(--shadow-dialog);
    color: var(--text);
  }
  h2 {
    margin: 0 0 var(--s-3);
    font: var(--t-heading);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--s-2);
  }
  li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--s-4);
    font: var(--t-body);
    color: var(--text-2);
  }
  .keys {
    display: flex;
    gap: var(--s-1);
  }
  kbd {
    font: var(--t-mono);
    padding: var(--s-0_5) var(--s-1_5);
    border: 1px solid var(--border-2);
    border-radius: var(--r-xs);
    background: var(--kbd);
    color: var(--text);
  }
</style>
