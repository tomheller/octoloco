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
  import type { ChecklistEntry, InboxRow, PrDetailView, PrSummary } from "../bindings";
  import { viewedStore, type ViewedStore } from "../stores/viewed";
  import ActivityTimeline from "./detail/ActivityTimeline.svelte";
  import Overview from "./detail/Overview.svelte";
  import StackContext from "./detail/StackContext.svelte";
  import ChangedSince from "./detail/ChangedSince.svelte";
  import Reviewers from "./detail/Reviewers.svelte";
  import ReviewThreads from "./detail/ReviewThreads.svelte";
  import Checks from "./detail/Checks.svelte";
  import FilesChanged from "./detail/FilesChanged.svelte";
  import LocalReviewNotes from "./detail/LocalReviewNotes.svelte";
  import DispositionActions from "./DispositionActions.svelte";
  import FollowUpReminder from "./FollowUpReminder.svelte";
  import { getContext } from "svelte";
  import CleanupSuggestion from "../worktree/CleanupSuggestion.svelte";
  import { WORKTREES_KEY, removeMessage, type WorktreesApi } from "../worktree/wiring";
  import type { WorktreeInfo_Serialize } from "../bindings";
  import { openExternal, type OpenUrl } from "../opener";

  let {
    row = null,
    viewed = viewedStore,
    load = (prId: string) => tauriApi.getPrDetail(prId),
    loadNote = async () => ({ ok: null }),
    saveNote = async () => ({ ok: null }),
    loadChecklist = async () => ({ ok: [] }),
    saveChecklist = async () => ({ ok: null }),
    actionsApi = tauriApi,
    refreshInbox = async () => {},
    now = Date.now(),
    open = openExternal,
    siblings = [],
    onselectpr = () => {},
  }: {
    row?: InboxRow | null;
    viewed?: ViewedStore;
    /** get_pr_detail through the Api wrapper (App passes its api's). */
    load?: Api["getPrDetail"];
    /** Private local review commands; App supplies the same Api used by its inbox. */
    loadNote?: Api["getPrNote"];
    saveNote?: Api["setPrNote"];
    loadChecklist?: Api["getPrChecklist"];
    saveChecklist?: Api["setPrChecklist"];
    actionsApi?: Pick<Api, "markDone" | "snooze" | "pin" | "unpin" | "undo"> & Partial<Pick<Api, "setPrReminder" | "clearPrReminder" | "getPrReminder">>;
    refreshInbox?: () => Promise<void>;
    now?: number;
    /** Opens a URL in the default browser (the opener; tests pass a double). */
    open?: OpenUrl;
    /** Other PRs the inbox lists; their cached summaries find this PR's stack parent and children (U22). */
    siblings?: InboxRow[];
    /** Called with a stack PR's node id; the inbox selects and opens it. */
    onselectpr?: (id: string) => void;
  } = $props();

  let detail = $state<PrDetailView | null>(null);
  /** The failure code ("NotFound", "Database" or "Unknown"), or null. */
  let failure = $state<string | null>(null);
  let localNote = $state<string | null>(null);
  let localChecklist = $state<ChecklistEntry[]>([]);
  let localReviewLoading = $state(false);
  let localReviewError = $state<string | null>(null);
  let noteSaving = $state(false);
  let checklistSaving = $state(false);

  const prId = $derived(row?.node_id ?? null);

  // U29: a merged or closed PR with a recorded worktree offers a cleanup.
  const worktreesApi = getContext<WorktreesApi | undefined>(WORKTREES_KEY);
  let prWorktree = $state<WorktreeInfo_Serialize | null>(null);
  let cleanupError = $state<string | null>(null);
  $effect(() => {
    const id = prId;
    prWorktree = null;
    cleanupError = null;
    if (id === null || !worktreesApi) return;
    let live = true;
    worktreesApi
      .list()
      .then((all) => {
        if (live) prWorktree = all.find((w) => w.pr_id === id) ?? null;
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  /** Cached summaries of the inbox's other PRs in this PR's repo, read through `load`. */
  let cachedSiblings = $state<PrSummary[]>([]);
  const siblingKey = $derived(
    row ? siblings.filter((s) => s.node_id !== row.node_id && s.repo_full_name === row.repo_full_name).map((s) => s.node_id).sort().join("|") : "",
  );

  $effect(() => {
    const ids = siblingKey === "" ? [] : siblingKey.split("|");
    cachedSiblings = [];
    if (ids.length === 0) return;
    let live = true;
    (async () => {
      const found: PrSummary[] = [];
      for (const id of ids) {
        try {
          const r = await load(id);
          if ("ok" in r && r.ok?.summary?.node_id === id) found.push(r.ok.summary);
        } catch {
          // a missing cache entry just leaves that PR out of the stack
        }
      }
      if (live) cachedSiblings = found;
    })();
    return () => {
      live = false;
    };
  });
  async function cleanUp() {
    const wt = prWorktree;
    if (!wt || !worktreesApi) return;
    try {
      await worktreesApi.remove(wt.id);
      prWorktree = null;
    } catch (e) {
      cleanupError = removeMessage(wt.path, e);
    }
  }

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

  $effect(() => {
    const id = prId;
    localNote = null;
    localChecklist = [];
    localReviewError = null;
    localReviewLoading = id !== null;
    noteSaving = false;
    checklistSaving = false;
    if (id === null) return;
    let live = true;
    (async () => {
      try {
        const [noteResult, checklistResult] = await Promise.all([loadNote(id), loadChecklist(id)]);
        if (!live) return;
        if ("ok" in noteResult) localNote = noteResult.ok;
        else localReviewError = "Private notes could not be loaded. The rest of the PR detail is still available.";
        if ("ok" in checklistResult) localChecklist = checklistResult.ok;
        else localReviewError = "Private notes could not be loaded. The rest of the PR detail is still available.";
      } catch {
        if (live) localReviewError = "Private notes could not be loaded. The rest of the PR detail is still available.";
      } finally {
        if (live) localReviewLoading = false;
      }
    })();
    return () => {
      live = false;
    };
  });

  async function persistNote(body: string) {
    const id = prId;
    if (id === null) return;
    noteSaving = true;
    localReviewError = null;
    try {
      const result = await saveNote(id, body);
      if (prId === id) {
        if ("ok" in result) localNote = body;
        else localReviewError = "Private note could not be saved. Check its length and try again.";
      }
    } catch {
      if (prId === id) localReviewError = "Private note could not be saved. Try again.";
    } finally {
      if (prId === id) noteSaving = false;
    }
  }

  async function persistChecklist(items: ChecklistEntry[]) {
    const id = prId;
    if (id === null) return;
    checklistSaving = true;
    localReviewError = null;
    try {
      const result = await saveChecklist(id, items);
      if (prId === id) {
        if ("ok" in result) localChecklist = items.map((item) => ({ ...item }));
        else localReviewError = "Checklist could not be saved. Check the item labels and try again.";
      }
    } catch {
      if (prId === id) localReviewError = "Checklist could not be saved. Try again.";
    } finally {
      if (prId === id) checklistSaving = false;
    }
  }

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
    <DispositionActions row={row} api={actionsApi} refresh={refreshInbox} {now} />
    {#if actionsApi.setPrReminder && actionsApi.clearPrReminder && actionsApi.getPrReminder}
      <FollowUpReminder {row} api={{ setPrReminder: actionsApi.setPrReminder, clearPrReminder: actionsApi.clearPrReminder, getPrReminder: actionsApi.getPrReminder }} {now} />
    {/if}
    {#if detail && prWorktree}
      <CleanupSuggestion
        prState={detail.summary.state === "MERGED" || detail.summary.state === "CLOSED" ? detail.summary.state : "OPEN"}
        hasWorktree={true}
        onconfirm={cleanUp}
      />
    {/if}
    {#if cleanupError}
      <p class="note" role="status" data-testid="cleanup-error">{cleanupError}</p>
    {/if}
    {#if failure}
      <p class="note" data-testid="detail-error" data-code={failure}>
        {failure === "NotFound"
          ? "No stored detail for this pull request yet; it appears after the next sync."
          : "Stored detail could not be read; the inbox stays usable."}
      </p>
    {/if}
    {#if detail}
      <StackContext pr={detail.summary} cached={cachedSiblings} onopen={onselectpr} />
      {#key row.node_id}
        <ChangedSince events={detail.events} lastViewedSha={row.last_viewed_sha} onseen={() => viewed.markViewed(row.node_id, row.head_sha ?? null)} />
      {/key}
      <ActivityTimeline events={detail.events} reviews={detail.reviews} />
      <Reviewers participants={detail.summary.participants} reviews={detail.reviews} />
      <ReviewThreads threads={detail.threads} prUrl={detail.summary.url} {open} />
      <Checks runs={detail.check_runs} headSha={detail.summary.head_sha} prUrl={detail.summary.url} {open} />
      <FilesChanged files={detail.files} total={detail.files_total ?? null} truncated={detail.files_truncated} />
      <LocalReviewNotes
        prId={row.node_id}
        note={localNote}
        checklist={localChecklist}
        loading={localReviewLoading}
        {noteSaving}
        {checklistSaving}
        error={localReviewError}
        saveNote={persistNote}
        saveChecklist={persistChecklist}
      />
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
