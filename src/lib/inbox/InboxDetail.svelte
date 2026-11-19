<script lang="ts">
  // Detail slot placeholder (U3; #73): the PR's title and url as text. The
  // real detail pane is a later item; this only proves the slot opens.
  import type { InboxRow } from "../bindings";

  let { row = null }: { row?: InboxRow | null } = $props();
</script>

<aside class="detail" aria-label="Pull request detail" data-testid="detail-slot" data-id={row?.node_id ?? ""}>
  {#if row}
    <p class="ref">{row.repo_full_name}#{row.number}</p>
    <h2 data-testid="detail-title">{row.title}</h2>
    <p class="url" data-testid="detail-url">{row.url}</p>
  {:else}
    <p class="empty">Select a pull request and press Enter to open it here.</p>
  {/if}
</aside>

<style>
  .detail {
    box-sizing: border-box;
    min-width: 0;
    padding: var(--s-5) var(--s-6);
    background: var(--surface);
    border-left: 1px solid var(--border);
    color: var(--text);
  }
  h2 {
    margin: 0 0 var(--s-2);
    font: var(--t-title);
  }
  .ref {
    margin: 0 0 var(--s-1);
    font: var(--t-mono);
    color: var(--muted);
  }
  .url {
    margin: 0;
    font: var(--t-mono);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
</style>
