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
  import { timelineEntries } from "./detail/timeline";
  import ActivityTimeline from "./detail/ActivityTimeline.svelte";
  import Overview from "./detail/Overview.svelte";
  import StackContext from "./detail/StackContext.svelte";
  import ChangedSince from "./detail/ChangedSince.svelte";
  import Reviewers from "./detail/Reviewers.svelte";
  import ReviewThreads from "./detail/ReviewThreads.svelte";
  import Checks from "./detail/Checks.svelte";
  import FilesChanged from "./detail/FilesChanged.svelte";
  import DetailSection from "./detail/DetailSection.svelte";
  import Conversation from "../review/Conversation.svelte";
  import { askWhy, commentWhy } from "../review/sendWords";
  import { stagedChanges } from "../review/staged.svelte";
  import LocalReviewNotes from "./detail/LocalReviewNotes.svelte";
  import DispositionActions from "./DispositionActions.svelte";
  import FollowUpReminder from "./FollowUpReminder.svelte";
  import { getContext, untrack } from "svelte";
  import CleanupSuggestion from "../worktree/CleanupSuggestion.svelte";
  import { WORKTREES_KEY, removeMessage, type WorktreesApi } from "../worktree/wiring";
  import type { WorktreeInfo_Serialize } from "../bindings";
  import { openExternal, type OpenUrl } from "../opener";
  import { claudeLink, loadReviewConfig, openClaude, renderPrompt, type OpenClaude } from "../claude/review";
  import Kbd from "../ui/Kbd.svelte";
  import Icon from "../shell/Icon.svelte";

  type Tab = "overview" | "activity" | "talk" | "threads" | "checks" | "files";
  let tab = $state<Tab>("overview");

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
    openInClaude = openClaude,
    siblings = [],
    onselectpr = () => {},
    onback = () => {},
    onworktree = null,
    onreview = null,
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
    actionsApi?: Pick<Api, "markDone" | "snooze" | "unsnooze" | "pin" | "unpin" | "undo"> & Partial<Pick<Api, "setPrReminder" | "clearPrReminder" | "getPrReminder" | "listRepos" | "sendReply" | "resolveThread" | "sendComment" | "askAgain" | "markTalkSeen" | "refresh">>;
    refreshInbox?: () => Promise<void>;
    now?: number;
    /** Opens a URL in the default browser (the opener; tests pass a double). */
    open?: OpenUrl;
    /** Hands a claude://code/new link to the OS (Claude desktop). */
    openInClaude?: OpenClaude;
    /** Other PRs the inbox lists; their cached summaries find this PR's stack parent and children (U22). */
    siblings?: InboxRow[];
    /** Called with a stack PR's node id; the inbox selects and opens it. */
    onselectpr?: (id: string) => void;
    /** Back to the list; shown only where the detail replaces it (under 1100 px). */
    onback?: () => void;
    /** Starts the open-in-worktree flow for the row (the same as the w key); without it the button is not shown. */
    onworktree?: ((row: InboxRow) => void) | null;
    /** Opens the review view (U58). */
    onreview?: ((row: InboxRow) => void) | null;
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
  /** Answering threads on GitHub (U68), where the host can. */
  const talk = $derived.by(() => {
    const { sendReply, resolveThread, refresh } = actionsApi;
    return sendReply && resolveThread && refresh ? { sendReply, resolveThread, refresh } : null;
  });
  /** A general comment, sent at once (U80). */
  async function comment(id: string, body: string): Promise<string | null> {
    const r = await actionsApi.sendComment!(id, body);
    if (!("ok" in r)) return commentWhy(r.error);
    // Shown as sent until the sync brings it.
    if (prId === id) detail?.talk.said.push({ id: `sent-${detail.talk.said.length}`, author_login: "You", body: body.trim(), cut: false, at: new Date().toISOString(), review: null, url: null, fresh: false });
    void actionsApi.refresh?.();
    return null;
  }
  async function askAgain(id: string, login: string): Promise<string | null> {
    const r = await actionsApi.askAgain!(id, login);
    if (!("ok" in r)) return askWhy(r.error);
    void actionsApi.refresh?.();
    return null;
  }
  /** What was on the screen is no longer new (U81). */
  function seenTalk(at: string) {
    if (!detail || !prId) return;
    for (const s of detail.talk.said) s.fresh = false;
    void actionsApi.markTalkSeen?.(prId, null, at);
  }
  function seenThread(id: string, at: string) {
    const t = detail?.threads.find((x) => x.id === id);
    if (!t || !prId) return;
    t.fresh = 0;
    void actionsApi.markTalkSeen?.(prId, id, at);
  }
  // A new PR starts on its Overview tab.
  $effect(() => {
    void prId;
    tab = "overview";
  });
  const tabs = $derived<{ id: Tab; label: string; n: number | null; fresh?: number }[]>([
    { id: "overview", label: "Overview", n: null },
    { id: "activity", label: "Activity", n: detail ? timelineEntries(detail.events, detail.reviews).length : null },
    { id: "talk", label: "Conversation", n: detail ? detail.talk.said.length : null, fresh: detail?.talk.said.filter((s) => s.fresh).length },
    { id: "threads", label: "Review threads", n: detail ? detail.threads.length : null, fresh: detail?.threads.reduce((n, t) => n + t.fresh, 0) },
    { id: "checks", label: "Checks", n: detail ? detail.check_runs.length : null },
    { id: "files", label: "Files changed", n: detail ? (detail.files_total ?? detail.files.length) : null },
  ]);
  function onTabKey(e: KeyboardEvent) {
    const i = tabs.findIndex((t) => t.id === tab);
    const next = e.key === "ArrowRight" ? i + 1 : e.key === "ArrowLeft" ? i - 1 : null;
    if (next === null) return;
    e.preventDefault();
    tab = tabs[(next + tabs.length) % tabs.length].id;
  }

  // Claude desktop hand-off: the repo's checkout, when it is cloned, becomes the session folder.
  let checkout = $state<string | null>(null);
  let claudeFailed = $state(false);
  $effect(() => {
    const repo = row?.repo_full_name.toLowerCase() ?? null;
    checkout = null;
    claudeFailed = false;
    if (repo === null) return;
    let live = true;
    Promise.resolve(actionsApi.listRepos?.())
      .then((r) => {
        if (live && r && "ok" in r) checkout = r.ok.find((x) => x.full_name.toLowerCase() === repo)?.local_path ?? null;
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });
  async function openClaudeSession() {
    if (!row) return;
    const url = detail?.summary.url ?? row.url;
    const prompt = renderPrompt(loadReviewConfig(), {
      url,
      repo: row.repo_full_name,
      number: row.number,
      title: detail?.summary.title ?? row.title,
    });
    claudeFailed = !(await openInClaude(claudeLink(prompt, checkout)));
  }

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

  // An assistant stages comments while its own window is in front (U82), so
  // coming back here is when to look. Only the number: the rest stays put.
  let focused = $state(0);
  $effect(() => {
    void stagedChanges.n;
    if (focused + stagedChanges.n === 0) return;
    const id = untrack(() => prId);
    if (id === null) return;
    void load(id).then((r) => {
      if ("ok" in r && prId === id && detail?.summary.node_id === id) detail.summary.staged = r.ok.summary.staged;
    }, () => {});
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
      // All at once: one slow or missing cache entry no longer holds up the rest.
      const results = await Promise.all(
        ids.map(async (id): Promise<PrSummary | null> => {
          try {
            const r = await load(id);
            return "ok" in r && r.ok?.summary?.node_id === id ? (r.ok.summary as PrSummary) : null;
          } catch {
            // a missing cache entry just leaves that PR out of the stack
            return null;
          }
        }),
      );
      const found = results.filter((s): s is PrSummary => s !== null);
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

  // The stored detail is read again when a sync updates the open PR (new
  // remote update time or head), keeping what is shown until the answer lands.
  const freshness = $derived(row ? `${row.remote_updated_at}|${row.head_sha ?? ""}` : "");
  let detailFor: string | null = null;
  $effect(() => {
    const id = prId;
    void freshness;
    if (detailFor !== id) {
      detail = null;
      failure = null;
    }
    detailFor = id;
    if (id === null) return;
    let live = true;
    (async () => {
      try {
        const r = await load(id);
        if (!live) return;
        if ("ok" in r && r.ok?.summary?.node_id === id) {
          detail = r.ok;
          failure = null;
        } else failure = "error" in r ? r.error : "NotFound";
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

<svelte:window onfocus={() => focused++} />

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
    <button type="button" class="back" data-testid="detail-back" onclick={() => onback()}><Icon name="chevron" size={12} />Back to inbox</button>
    <button type="button" class="close" data-testid="detail-close" aria-label="Close details" title="Close (Esc)" onclick={() => onback()}><Icon name="x" size={14} /></button>
    <div class="top">
      <Overview {row} summary={detail?.summary ?? null} part={detail ? "head" : "all"} onopen={(u) => void open(u)} reasons={detail?.reasons ?? null} />
      <div class="act-row">
        <DispositionActions row={row} api={actionsApi} refresh={refreshInbox} {now} />
        <button type="button" class="btn open-link" data-testid="open-in-browser" onclick={() => void open(row.url)}>
          <Icon name="open" size={14} />Open in browser<Kbd keys="o" />
        </button>
        {#if onreview}
          <button type="button" class="btn" data-testid="detail-review" onclick={() => onreview(row)}>
            <Icon name="changes" size={14} />Review changes{#if detail?.summary.staged}<span class="to-check" data-testid="detail-staged" title="Comments an assistant staged for you to check">{detail.summary.staged} to check</span>{/if}<Kbd keys="r" />
          </button>
        {/if}
        {#if onworktree}
          <button type="button" class="btn" data-testid="detail-worktree" onclick={() => onworktree(row)}>
            <Icon name="worktree" size={14} />Worktree<Kbd keys="w" />
          </button>
        {/if}
      </div>
    </div>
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
      {#key row.node_id}
        <ChangedSince events={detail.events} lastViewedSha={row.last_viewed_sha} newEvents={row.new_events_since_viewed} onseen={() => viewed.markViewed(row.node_id, row.head_sha ?? null)} />
      {/key}
      <div class="cols">
        <div class="main">
          <div class="tabs" role="tablist" aria-label="Detail sections" tabindex="-1" onkeydown={onTabKey}>
            {#each tabs as t (t.id)}
              <button
                type="button"
                role="tab"
                id="tab-{t.id}"
                aria-selected={tab === t.id}
                aria-controls="panel-{t.id}"
                tabindex={tab === t.id ? 0 : -1}
                onclick={() => (tab = t.id)}
              >{t.label}{#if t.n !== null}<span class="n">{t.n}</span>{/if}{#if t.fresh}<span class="n new" data-testid="tab-new">{t.fresh} new</span>{/if}</button>
            {/each}
          </div>
          <div role="tabpanel" id="panel-overview" aria-labelledby="tab-overview" hidden={tab !== "overview"}>
            <Overview {row} summary={detail.summary} part="facts" onopen={(u) => void open(u)} />
            <StackContext pr={detail.summary} cached={cachedSiblings} onopen={onselectpr} />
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
          </div>
          <div role="tabpanel" id="panel-activity" aria-labelledby="tab-activity" hidden={tab !== "activity"}>
            <ActivityTimeline events={detail.events} reviews={detail.reviews} newEvents={row.new_events_since_viewed} />
          </div>
          <div role="tabpanel" id="panel-talk" aria-labelledby="tab-talk" hidden={tab !== "talk"}>
            <DetailSection id="talk" title="Conversation" hideTitle><Conversation talk={detail.talk} prId={row.node_id} shown={tab === "talk"} {open} {now} oncomment={actionsApi.sendComment && ((b) => comment(row.node_id, b))} onseen={seenTalk} /></DetailSection>
          </div>
          <div role="tabpanel" id="panel-threads" aria-labelledby="tab-threads" hidden={tab !== "threads"}>
            <ReviewThreads threads={detail.threads} total={detail.threads_total} prUrl={detail.summary.url} {open} prId={row.node_id} {talk} shown={tab === "threads"} onseen={seenThread} />
          </div>
          <div role="tabpanel" id="panel-checks" aria-labelledby="tab-checks" hidden={tab !== "checks"}>
            <Checks runs={detail.check_runs} headSha={detail.summary.head_sha} prUrl={detail.summary.url} {open} />
          </div>
          <div role="tabpanel" id="panel-files" aria-labelledby="tab-files" hidden={tab !== "files"}>
            <FilesChanged files={detail.files} total={detail.files_total ?? null} truncated={detail.files_truncated} onreview={onreview && (() => onreview(row))} />
          </div>
        </div>
        <div class="side" aria-label="Reviewers and context">
          <Reviewers participants={detail.summary.participants} reviews={detail.reviews} author={detail.summary.author_login} onask={actionsApi.askAgain && detail.summary.own && detail.summary.state === "OPEN" ? (l) => askAgain(row.node_id, l) : null} />
          <section class="local" data-testid="detail-local">
            <h3>Local</h3>
            <div class="lbody">
              {#if prWorktree}
                <p class="mono"><Icon name="worktree" size={13} /> {prWorktree.path}</p>
              {:else}
                <p><Icon name="worktree" size={13} /> No worktree yet <span class="hint">press <Kbd keys="w" /></span></p>
              {/if}
              <div class="claude" data-testid="claude-hand-off">
                <button type="button" class="btn" data-testid="open-in-claude" onclick={() => void openClaudeSession()}>
                  <Icon name="bot" size={14} /> Open in Claude
                </button>
                <p class="hint small" data-testid="claude-folder">
                  {#if checkout}Session folder: <span class="mono">{checkout}</span>{:else}No checkout of this repo: opens without a folder.{/if}
                </p>
                {#if claudeFailed}<p class="msg err" role="alert">Could not open Claude. Is the desktop app installed?</p>{/if}
              </div>
            </div>
          </section>
        </div>
      </div>
    {/if}
  {:else}
    <p class="empty">Select a pull request and press Enter to open it here.</p>
  {/if}
</aside>

<style>
  .detail {
    position: relative;
    box-sizing: border-box;
    outline: none;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    /* The content never grows past --detail-max-w: on a wide window the extra
       width becomes side margin instead of very long lines. */
    padding: var(--s-5) max(var(--s-6), calc((100% - var(--detail-max-w)) / 2));
    background: var(--surface);
    border-left: 1px solid var(--border);
    color: var(--text);
  }
  .back {
    display: none;
    align-items: center;
    gap: var(--s-1);
    margin-bottom: var(--s-3);
    padding: var(--s-1) var(--s-2);
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text-2);
    font: var(--t-chip);
    cursor: pointer;
  }
  .close {
    position: absolute;
    top: var(--s-3);
    right: var(--s-3);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border: 1px solid var(--border-2);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text-2);
    cursor: pointer;
  }
  .close:hover { background: var(--hover); color: var(--text); }
  .close:focus-visible { outline: 2px solid var(--needs); outline-offset: 1px; }
  .back :global(svg) {
    transform: rotate(180deg);
  }
  @media (max-width: 1099px) {
    .back {
      display: inline-flex;
    }
    .close { display: none; }
  }
  .top { padding-bottom: var(--s-2); }
  @media (min-width: 1100px) {
    .top { padding-right: var(--s-6); }
  }
  /* The action bar: one quiet strip under the header. */
  .to-check { padding: 1px var(--s-1); border-radius: var(--r-pill); background: var(--attn-bg); color: var(--attn-fg); font: var(--t-chip); }
  .act-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-2);
    margin-bottom: var(--s-6);
  }
  .open-link { padding: 0 var(--s-3); }
  .cols { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--s-5); align-items: start; }
  /* The reviewers panel sits to the right once the detail column is wide enough
     (DESIGN.md "Responsive"); narrower, it stacks under the tabs. */
  .detail { container-type: inline-size; }
  @container (min-width: 860px) {
    .cols { grid-template-columns: minmax(0, 1fr) 272px; }
    .side { position: sticky; top: 0; }
  }
  /* Wide windows: a roomier reviewers column, and the tab strip stops scrolling. */
  @container (min-width: 1200px) {
    .cols { grid-template-columns: minmax(0, 1fr) 340px; gap: var(--s-6); }
  }
  .tabs {
    display: flex;
    gap: var(--s-1);
    border-bottom: 1px solid var(--border);
    margin-bottom: var(--s-4);
    overflow-x: auto;
    scrollbar-width: thin;
  }
  .tabs button {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    height: 38px;
    padding: 0 var(--s-3);
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--text-2);
    font: var(--t-row);
    white-space: nowrap;
    cursor: pointer;
  }
  .tabs button:hover { color: var(--text); }
  .tabs button[aria-selected="true"] { border-bottom-color: var(--needs); color: var(--text); font-weight: 500; }
  .n {
    color: var(--muted);
    font: var(--t-mono);
    font-size: 11.5px;
  }
  .n.new { color: var(--needs-fg); }
  .side { min-width: 0; }
  .local { margin: 0 0 var(--s-7); }
  .local h3 { margin: 0 0 var(--s-3); font: var(--t-chip); font-weight: 500; color: var(--muted); }
  .local p {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--s-1_5);
    margin: 0;
    font: var(--t-body);
    overflow-wrap: anywhere;
  }
  .local .mono { font: var(--t-mono); }
  .local .hint { display: inline-flex; align-items: center; gap: var(--s-1); color: var(--muted); }
  .claude { display: flex; flex-direction: column; align-items: flex-start; gap: var(--s-2); margin-top: var(--s-3); padding-top: var(--s-3); border-top: 1px solid var(--border); }
  .claude .btn { display: inline-flex; align-items: center; gap: var(--s-2); }
  .claude .small { margin: 0; font: var(--t-chip); }
  .claude .msg.err { margin: 0; color: var(--fail-fg); font: var(--t-chip); }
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
