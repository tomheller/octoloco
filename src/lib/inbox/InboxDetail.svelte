<script lang="ts">
  // PR detail pane (U3 #73; U9 parts 2 and 3, items 117 and 118): the split view next to the list.
  // It reads the PR's stored detail through get_pr_detail and shows it as
  // sections, each its own component under ./detail/. The header always comes
  // from the row first, so the pane renders before the answer and when the
  // command fails (NotFound or Database).
  // Focusing the pane marks the PR viewed (U11; #89, #95): last_viewed_at and,
  // when the row carries one, the head sha as last_viewed_sha. The row's
  // stored head_sha and last_viewed_sha are exposed so newCommitsSince can
  // count from the last view.
  import { tauriApi, type Api } from "../api";
  import type { InboxRow, PrDetailView } from "../bindings";
  import { viewedStore, type ViewedStore } from "../stores/viewed";
  import ActivityTimeline from "./detail/ActivityTimeline.svelte";
  import Overview from "./detail/Overview.svelte";
  import Reviewers from "./detail/Reviewers.svelte";
  import ReviewThreads from "./detail/ReviewThreads.svelte";
  import Checks from "./detail/Checks.svelte";
  import FilesChanged from "./detail/FilesChanged.svelte";
  import { openExternal, type OpenUrl } from "../opener";

  let {
    row = null,
    viewed = viewedStore,
    load = (prId: string) => tauriApi.getPrDetail(prId),
    open = openExternal,
  }: {
    row?: InboxRow | null;
    viewed?: ViewedStore;
    /** get_pr_detail through the Api wrapper (App passes its api's). */
    load?: Api["getPrDetail"];
    /** Opens a URL in the default browser (the opener; tests pass a double). */
    open?: OpenUrl;
  } = $props();

  let detail = $state<PrDetailView | null>(null);
  /** The failure code ("NotFound", "Database" or "Unknown"), or null. */
  let failure = $state<string | null>(null);

  const prId = $derived(row?.node_id ?? null);

  $effect(() => {
    const id = prId;
    detail = null;
    failure = null;
    if (id === null) return;
    let live = true;
    (async () => {
      try {
        const r = await load(id);
        if (!live) return;
        if ("ok" in r && r.ok?.summary?.node_id === id) detail = r.ok;
        else failure = "error" in r ? r.error : "NotFound";
      } catch {
        if (live) failure = "Unknown";
      }
    })();
    return () => {
      live = false;
    };
  });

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
  data-detail={detail ? "loaded" : failure ? "failed" : row ? "loading" : "empty"}
  tabindex="-1"
  {onfocusin}
>
  {#if row}
    <Overview {row} summary={detail?.summary ?? null} />
    {#if failure}
      <p class="note" data-testid="detail-error" data-code={failure}>
        {failure === "NotFound"
          ? "No stored detail for this pull request yet; it appears after the next sync."
          : "Stored detail could not be read; the inbox stays usable."}
      </p>
    {/if}
    {#if detail}
      <ActivityTimeline events={detail.events} reviews={detail.reviews} />
      <Reviewers participants={detail.summary.participants} reviews={detail.reviews} />
      <ReviewThreads threads={detail.threads} prUrl={detail.summary.url} {open} />
      <Checks runs={detail.check_runs} headSha={detail.summary.head_sha} prUrl={detail.summary.url} {open} />
      <FilesChanged files={detail.files} total={detail.files_total ?? null} truncated={detail.files_truncated} />
      <!-- Every U9 section is in place: Overview, Activity timeline, Reviewers,
           Review threads, Checks, Files changed. A new section is its own
           component under ./detail/ wrapped in DetailSection. -->
    {/if}
  {:else}
    <p class="empty">Select a pull request and press Enter to open it here.</p>
  {/if}
</aside>

<style>
  .detail {
    box-sizing: border-box;
    outline: none;
    min-width: 0;
    overflow-y: auto;
    padding: var(--s-5) var(--s-6);
    background: var(--surface);
    border-left: 1px solid var(--border);
    color: var(--text);
  }
  .note {
    margin: 0 0 var(--s-4);
    font: var(--t-body);
    color: var(--muted);
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
</style>
