<script lang="ts">
  // Detail slot placeholder (U3; #73): the PR's title and url as text. The
  // real detail pane is a later item; this only proves the slot opens.
  // Focusing the pane marks the PR viewed (U11; #89): last_viewed_at and,
  // when the row carries one, the head sha as last_viewed_sha. The row's
  // stored head_sha and last_viewed_sha (#95) are exposed so newCommitsSince
  // can count from the last view.
  import type { InboxRow } from "../bindings";
  import { viewedStore, type ViewedStore } from "../stores/viewed";

  let { row = null, viewed = viewedStore }: { row?: InboxRow | null; viewed?: ViewedStore } = $props();

  function onfocusin() {
    if (!row) return;
    viewed.markViewed(row.node_id, row.head_sha ?? null);
  }
</script>

<aside
  class="detail"
  aria-label="Pull request detail"
  data-testid="detail-slot"
  data-id={row?.node_id ?? ""}
  data-head-sha={row?.head_sha ?? ""}
  data-last-viewed-sha={row?.last_viewed_sha ?? ""}
  tabindex="-1"
  {onfocusin}
>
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
    outline: none;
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
