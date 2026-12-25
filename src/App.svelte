<script lang="ts">
  // Wires the shell to the backend through the Api wrapper. Everything it
  // shows is derived by the pure functions in lib/status; this file only
  // collects inputs.
  import { onMount, setContext, tick, untrack } from "svelte";
  import Shell from "./lib/shell/Shell.svelte";
  import StatusScreen from "./lib/status/StatusScreen.svelte";
  import Settings from "./lib/shell/Settings.svelte";
  import OrgPicker from "./lib/orgs/OrgPicker.svelte";
  import Inbox from "./lib/inbox/Inbox.svelte";
  import KeymapHelp from "./lib/keyboard/KeymapHelp.svelte";
  import Palette, { type PaletteAction } from "./lib/palette/Palette.svelte";
  import Manager from "./lib/worktree/Manager.svelte";
  import { WORKTREES_KEY, describeWorktreeScan, removeMessage, tauriWorktrees, type WorktreesApi } from "./lib/worktree/wiring";
  import type { AccountInfo, ScanSummary, WorktreeInfo_Serialize } from "./lib/bindings";
  import OpenFlow from "./lib/worktree/OpenFlow.svelte";
  import ReviewView from "./lib/review/ReviewView.svelte";
  import type { SessionState } from "./lib/inbox/sessionState";
  import { planFor, type LaunchChoice, type OpenPlan } from "./lib/worktree/openFlow";
import { claudeLink, loadReviewConfig, openClaude, renderPrompt } from "./lib/claude/review";
  import { batchAdvice, clearFailure, isFailure, MESSAGES as CLONE_MESSAGES, recordFailure, stopsBatch } from "./lib/repos/failures";
  import BranchMap from "./lib/repos/BranchMap.svelte";
  import Repos from "./lib/repos/Repos.svelte";
  import OrgFailures from "./lib/status/OrgFailures.svelte";
  import Wizard, { type CloneFolder } from "./lib/onboarding/Wizard.svelte";
  import { firstRunDone, markFirstRunDone } from "./lib/onboarding/firstRun";
  import { commands } from "./lib/bindings";
  import Workspaces from "./lib/workspaces/Workspaces.svelte";
  import type { Workspace, WorkspaceError } from "./lib/bindings";
  import Mute from "./lib/workspaces/Mute.svelte";
  import type { InboxRow } from "./lib/bindings";
  import { inboxWithoutMuted } from "./lib/workspaces/Mute.svelte";
  import { createInboxScreen } from "./lib/inbox/screen";
  import { createKeymap, type Keymap } from "./lib/keyboard/keymap";
  import { APP_KEYMAP, WORKSPACE_DIGITS, stepTab } from "./lib/keyboard/rowKeys";
  import type { SessionOrder, SessionPrResult, UndoToken_Serialize } from "./lib/bindings";
  import { createQueryStore } from "./lib/stores/query";
  import { createSearchChips } from "./lib/stores/chips";
  import { anyOrgEnabled, firstRunSteps, orgListView } from "./lib/orgs/picker";
  import { ghPanel } from "./lib/status/ghPanel";
  import { syncRunView } from "./lib/status/syncRun";
  import type { MapPr, Org } from "./lib/bindings";
  import { isPrList, type InboxBucketView, type View } from "./lib/shell/view";
  import { tauriApi, type Api } from "./lib/api";
  import { localHhMm, safeTime, statusPill, type GhResultIn, type ScopeRowIn, type SyncEventIn } from "./lib/status/pill";
  import { ghEntry } from "./lib/status/gh";
  import { storedGhResult } from "./lib/status/storedGh";
  import type { GhPhase } from "./lib/status/ghPanel";
  import { DEFAULT_STALE_MS, initialSyncRun, syncRunReducer, type SyncRunAction, type SyncRunState } from "./lib/status/syncRun";
  import { applyTheme, loadTheme, setTheme, type ThemeChoice } from "./lib/theme";
  import UpdateBanner from "./lib/updates/UpdateBanner.svelte";
  import { createUpdater, type UpdaterApi } from "./lib/updates/updater";
  import { tauriUpdater } from "./lib/updates/wiring";

  let {
    api = tauriApi,
    formatTime,
    clock = () => Date.now(),
    staleMs = DEFAULT_STALE_MS,
    tickMs = 30_000,
    worktreesApi = tauriWorktrees,
    scanClones = () => commands.scanClones(),
    updates = tauriUpdater,
  }: {
    /** The in-app updater's backend (null turns updates off); tests pass a double or null. */
    updates?: UpdaterApi | null;
    api?: Api;
    formatTime?: (ms: number) => string;
    /** Injected clock for the sync-run staleness timeout. */
    clock?: () => number;
    staleMs?: number;
    tickMs?: number;
    /** list_worktrees and remove_worktree (U13); tests pass a double. */
    worktreesApi?: WorktreesApi;
    /** scan_clones (U7 clone step); tests pass a double. */
    scanClones?: () => Promise<{ matched: number; unmatched: number } & Partial<ScanSummary>>;
  } = $props();

  // Looks for new releases after start and daily, never during a sync.
  // svelte-ignore state_referenced_locally
  const updater = updates ? createUpdater(updates, { isBusy: () => run.phase === "syncing" }) : null;

  // The PR detail pane reads the same commands to offer a cleanup (U29).
  // The context value is fixed for the app's lifetime.
  // svelte-ignore state_referenced_locally
  setContext(WORKTREES_KEY, worktreesApi);
  let worktrees = $state<WorktreeInfo_Serialize[]>([]);
  /** The code root, so the Worktrees view can show paths relative to it. */
  let codeRoot = $state("");
  async function loadWorktrees() {
    api.getSettings().then((r) => { if ("ok" in r) codeRoot = r.ok.worktree_root; }).catch(() => {});
    try {
      worktrees = await worktreesApi.list();
    } catch {
      worktrees = [];
    }
  }
  // The recorded ones show at once; then the disk is asked for ones made elsewhere (W16).
  $effect(() => {
    if (view === "worktrees") void loadWorktrees().then(() => scanWorktrees()).catch(() => {});
  });
  async function scanWorktrees(): Promise<string> {
    if (!worktreesApi.scan) return "";
    const found = await worktreesApi.scan();
    await loadWorktrees();
    return describeWorktreeScan(found);
  }
  async function removeWorktreeByPath(path: string) {
    const wt = worktrees.find((w) => w.path === path);
    if (!wt) throw new Error(removeMessage(path, "NotFound"));
    try {
      await worktreesApi.remove(wt.id);
    } catch (e) {
      throw new Error(removeMessage(path, e));
    }
    await loadWorktrees();
  }

  const MAX_EVENTS = 20;

  // U7: the wizard shows on a clean launch (no enabled org, not completed before).
  let wizardDone = $state(firstRunDone());
  /** Latched on a clean launch so enabling an org mid-wizard does not close it. */
  let wizardActive = $state(false);
  let wizardFolders = $state<CloneFolder[]>([]);
  const showWizard = $derived(wizardActive && !wizardDone);
  function finishWizard() {
    markFirstRunDone();
    wizardDone = true;
    view = "inbox";
  }
  let wizardRoot = $state("~/code");
  let wizardPending = $state(0);
  let wizardCloning = $state<{ done: number; total: number } | null>(null);
  async function loadWizardClones() {
    const [st, rp] = await Promise.all([api.getSettings(), api.listRepos()]);
    if ("ok" in st) wizardRoot = st.ok.worktree_root;
    if ("ok" in rp) wizardPending = rp.ok.filter((r) => !r.local_path && !r.is_archived && r.open_prs > 0).length;
  }
  async function saveWizardRoot(root: string) {
    if (!root) return;
    const st = await api.getSettings();
    if (!("ok" in st)) return;
    const r = await api.setSettings({ ...st.ok, worktree_root: root });
    if ("ok" in r) wizardRoot = root;
  }
  let wizardFailed = $state<Array<{ id: number; name: string; reason: string }>>([]);
  let wizardStopped = $state<string | null>(null);
  /** Clone the repos with open PRs over SSH, or over HTTPS when `ssh` is false (or just the failed ones again). */
  async function clonePending(onlyFailed = false, ssh = true) {
    const rp = await api.listRepos();
    if (!("ok" in rp)) return;
    const failedIds = new Set(wizardFailed.map((f) => f.id));
    const todo = rp.ok.filter((r) => !r.local_path && !r.is_archived && r.open_prs > 0 && (!onlyFailed || failedIds.has(r.repo_id)));
    wizardCloning = { done: 0, total: todo.length };
    wizardStopped = null;
    const failed: typeof wizardFailed = [];
    for (const r of todo) {
      const res = await api.cloneRepo(r.repo_id, ssh);
      if (!("ok" in res) && isFailure(res.error)) {
        failed.push({ id: r.repo_id, name: r.full_name, reason: CLONE_MESSAGES[res.error] });
        recordFailure(r.repo_id, res.error);
        if (stopsBatch(res.error)) {
          wizardStopped = batchAdvice(res.error);
          break;
        }
      } else clearFailure(r.repo_id);
      wizardCloning = { done: (wizardCloning?.done ?? 0) + 1, total: todo.length };
    }
    wizardFailed = failed;
    wizardCloning = null;
    await loadWizardClones();
  }
  $effect(() => {
    void lastFinished; // after the first sync the catalog has repos to clone
    if (showWizard) void loadWizardClones();
  });
  async function scanForWizard() {
    try {
      const r = await scanClones();
      wizardFolders = [{ path: "Configured clone folders", matched: r.matched }];
    } catch {
      wizardFolders = [];
    }
  }

  let gh = $state<GhResultIn | null>(null);
  let scopes = $state<ScopeRowIn[]>([]);
  let scopesRead = $state(false);
  let events = $state<SyncEventIn[]>([]);
  let online = $state(typeof navigator === "undefined" ? true : navigator.onLine !== false);
  let now = $state(Date.now());
  let theme = $state<ThemeChoice>(loadTheme());
  let ghPhase = $state<GhPhase>("idle");
  let run = $state(initialSyncRun);
  /** The run state right after the last done event; the stepper reads it so
   *  a later run in flight never undoes a finished first sync. */
  let lastFinished = $state<SyncRunState | null>(null);
  let view = $state<View>("inbox");
  // Settings with unsaved changes stays on screen until the user has said what
  // to do with them, wherever the navigation came from.
  let settingsDirty = $state(false);
  const shownView = $derived<View>(settingsDirty ? "settings" : view);
  /**
   * `/` and the title bar's search: on a PR list it is the inbox filter; the
   * Repos view has its own filter box, which gets the focus; every other
   * screen goes to the inbox first, so the search always has somewhere to type.
   */
  function openSearch() {
    if (view === "repos") {
      search.close();
      (document.querySelector('input[aria-label="Filter repos"]') as HTMLInputElement | null)?.focus();
    } else if (!isPrList(view)) {
      view = "inbox";
    }
  }
  /** U41: GitHub is rate limiting when a stored sample has nothing remaining before its reset. */
  const rateLimited = $derived.by(() => {
    const samples = gh && "ok" in gh && Array.isArray(gh.ok.rate_limits) ? gh.ok.rate_limits : [];
    return samples.some((r: { remaining?: unknown; reset?: unknown }) =>
      r?.remaining === 0 && (typeof r.reset !== "number" || r.reset * 1000 > now));
  });
  const inboxBucketView = $derived<InboxBucketView | null>(
    view === "Pinned" || view === "Waiting" || view === "Done" || view === "Snoozed" ? view : null,
  );
  /** Stored orgs as list_orgs last returned them; null until known. */
  let orgs = $state<Org[] | null>(null);
  /** The gh accounts and their orgs; rows are marked with theirs when there are two or more. */
  let accounts = $state<AccountInfo[]>([]);
  async function loadAccounts() {
    try {
      const r = await api.listAccounts();
      if ("ok" in r && Array.isArray(r.ok)) accounts = r.ok;
    } catch {
      // keep what we had
    }
  }
  async function switchAccount(login: string, on: boolean) {
    const r = await api.setAccountEnabled(login, on);
    if (!("ok" in r)) return;
    if (on) await api.refreshOrgs();
    await Promise.all([loadAccounts(), loadOrgs()]);
  }
  $effect(() => {
    void view; // a switch in Settings shows up when the user comes back
    void loadAccounts();
  });

  // The central keymap (U5), attached to window on mount; screens register
  // their bindings on it. The inbox store loads through the Api wrapper only.
  const keymap = createKeymap({ table: APP_KEYMAP });
  let helpOpen = $state(false);
  /** U24: the token of the last disposition (done, snooze, pin, unpin); Cmd/Ctrl+Z undoes it. */
  let lastUndo: UndoToken_Serialize | null = null;
  function remember<A extends unknown[]>(f: (...a: A) => ReturnType<Api["markDone"]>) {
    return async (...a: A) => {
      const r = await f(...a);
      if ("ok" in r) lastUndo = r.ok;
      return r;
    };
  }
  const dispositionApi = {
    markDone: remember((id: string) => api.markDone(id)),
    snooze: remember((id: string, until: string) => api.snooze(id, until)),
    unsnooze: remember((id: string) => api.unsnooze(id)),
    pin: remember((id: string) => api.pin(id)),
    unpin: remember((id: string) => api.unpin(id)),
    undo: (t: UndoToken_Serialize) => api.undo(t),
    setPrReminder: (id: string, due: string) => api.setPrReminder(id, due),
    clearPrReminder: (id: string) => api.clearPrReminder(id),
    getPrReminder: (id: string) => api.getPrReminder(id),
    listRepos: () => api.listRepos(),
    planReviewSession: (minutes: number, order: SessionOrder) => api.planReviewSession(minutes, order),
    recordReviewSession: (id: string, results: SessionPrResult[]) => api.recordReviewSession(id, results),
    sendReply: (prId: string, threadId: string, body: string) => api.sendReply(prId, threadId, body),
    resolveThread: (prId: string, threadId: string, on: boolean) => api.resolveThread(prId, threadId, on),
    sendComment: (prId: string, body: string) => api.sendComment(prId, body),
    askAgain: (prId: string, login: string) => api.askAgain(prId, login),
    markTalkSeen: (prId: string, threadId: string | null, at: string) => api.markTalkSeen(prId, threadId, at),
    refresh: () => api.refresh(),
  };
  async function undoLast() {
    const t = lastUndo;
    if (!t) return;
    lastUndo = null;
    const r = await api.undo(t);
    if ("ok" in r) await inbox.refresh();
  }
  /** Registers the navigation keys (U24) and the inbox, help and palette keys on `km`. */
  function registerNav(km: Keymap) {
    const offs = [
      km.register("go.waiting", () => (view = "Waiting")),
      km.register("tab.prev", () => (view = stepTab(view, -1) ?? view)),
      km.register("tab.next", () => (view = stepTab(view, 1) ?? view)),
      km.register("disposition.undo", () => void undoLast()),
      // U24: g 1-9 selects the n-th stored workspace, the way the Workspaces view does (U31).
      ...WORKSPACE_DIGITS.map((d) =>
        km.register(`go.workspace.${d}`, () => {
          const w = workspaceList[Number(d) - 1];
          if (w) void selectWorkspace(w.name);
        }),
      ),
    ];
    return () => offs.forEach((off) => off());
  }
  const inbox = createInboxScreen({
    inboxList: (bucket, repoId) => api.inboxList(bucket, repoId),
    inboxCounts: () => api.inboxCounts(),
  });
  // U26: the search box's query and its filter-chip pills, shown above the inbox.
  const queryStore = createQueryStore();
  const search = createSearchChips(queryStore);

  const orgView = $derived(orgListView(orgs));
  /** U15: stored workspaces; the Workspaces view creates, renames and deletes them. */
  let workspaceList = $state<Workspace[]>([]);
  async function loadWorkspaces() {
    const r = await api.listWorkspaces();
    if ("ok" in r) {
      workspaceList = r.ok;
      workspacesLoaded = true;
    }
  }
  let workspacesLoaded = $state(false);
  // Read the stored list each time the view opens; the view takes it as its start.
  $effect(() => {
    if (view === "workspaces") {
      workspacesLoaded = false;
      void loadWorkspaces();
    }
  });
  const WORKSPACE_ERRORS: Record<WorkspaceError | "Unknown", string> = {
    InvalidName: "That name is empty, too long or already used.",
    UnknownWorkspace: "That workspace no longer exists.",
    Database: "The workspace could not be saved. Try again.",
    Unknown: "The workspace could not be saved. Try again.",
  };
  async function saveWorkspace(run: () => Promise<{ ok: unknown } | { error: WorkspaceError | "Unknown" }>): Promise<string | null> {
    const r = await run();
    if ("error" in r) return WORKSPACE_ERRORS[r.error];
    await loadWorkspaces();
    return null;
  }
  const workspaceId = (name: string) => workspaceList.find((w) => w.name === name)?.id;
  /** U32: the workspace the Mute panel mutes in (the one list_workspace_repos reads). */
  const MUTE_WORKSPACE_ID = 1;
  /** U32: muted repo names as the backend stores them; the inbox leaves their rows out. */
  let mutedRepos = $state<string[]>([]);
  function setMutedRepos(names: string[]) {
    const changed = names.length !== mutedRepos.length || names.some((n) => !mutedRepos.includes(n));
    mutedRepos = names;
    if (changed) inbox.refresh();
  }

  /** G3, W8: the worktree flow for the focused row (the w key); null when closed. */
  let openFlow = $state<{ prId: string; plan: OpenPlan; repoId: number; repoFullName: string; url: string; number: number; title: string } | null>(null);
  async function startOpenFlow() {
    const row = inboxScreen?.focusedPr();
    if (!row || openFlow) return;
    const r = await api.getSettings();
    if (!("ok" in r)) return;
    const repos = await api.listRepos();
    const local = "ok" in repos ? (repos.ok.find((x) => x.repo_id === row.repo_id)?.local_path ?? null) : null;
    const plan = planFor(row.repo_full_name, row.number, r.ok, local);
    if (plan) openFlow = { prId: row.node_id, plan, repoId: row.repo_id, repoFullName: row.repo_full_name, url: row.url, number: row.number, title: row.title };
  }
  /** U58: the PR whose changes fill the window (the r key); null when closed. */
  let review = $state<{ node_id: string; repo_id: number; repo_full_name: string; number: number; title: string } | null>(null);
  /** U67: the running review session, and what was just sent, for the review view. */
  let session = $state.raw<SessionState | null>(null);
  let justSent = $state<string | null>(null);
  $effect(() => {
    // The session ended from the review view: its summary is behind it.
    if (session === null && untrack(() => inSession)) review = null;
    inSession = session !== null && review?.node_id === session.id;
  });
  let inSession = false;
  /** U77: the repo whose branch map takes the Repos view's place; null shows the list. */
  let mapOf = $state<{ repo_id: number; full_name: string } | null>(null);
  function reviewFromMap(p: MapPr) {
    if (mapOf) review = { node_id: p.node_id, repo_id: mapOf.repo_id, repo_full_name: mapOf.full_name, number: p.number, title: p.title };
  }
  async function openFromMap(p: MapPr) {
    view = "inbox";
    await tick();
    // One the inbox leaves out, such as a muted repo's, still has its changes.
    if (!inboxScreen?.openPr(p.node_id)) {
      view = "repos";
      reviewFromMap(p);
    }
  }
  function startReview() {
    const row = inboxScreen?.focusedPr();
    if (row && !openFlow) review = row;
  }
  /** Starts the chosen launch for a ready worktree: editor, terminal, or a Claude Code session in the worktree folder. */
  async function launchWorktree(path: string, launch: LaunchChoice) {
    try {
      if (launch === "claude") {
        const f = openFlow;
        if (!f) return;
        const prompt = renderPrompt(loadReviewConfig(), { url: f.url, repo: f.repoFullName, number: f.number, title: f.title });
        await openClaude(claudeLink(prompt, path));
      } else {
        await api.launchWorktree(path, launch === "terminal" ? "Terminal" : "Editor");
      }
    } catch {
      // the worktree is open either way; the launch can be repeated by hand
    }
  }
  /** The inbox no longer hosts the mute panel (U42), so the stored mutes are read here. */
  async function loadMutedRepos() {
    try {
      const r = await api.listWorkspaceRepos(MUTE_WORKSPACE_ID);
      if ("ok" in r) setMutedRepos(r.ok.filter((x) => x.muted).map((x) => x.full_name));
    } catch {
      // unknown: the backend inbox view still leaves muted repos out
    }
  }
  /** U31: the selected workspace and the repo ids it scopes the inbox to; null shows every repo. */
  let selectedWorkspace = $state<string | null>(null);
  let scopeRepoIds = $state<Set<number> | null>(null);
  let scopeError = $state<string | null>(null);
  async function selectWorkspace(name: string | null) {
    scopeError = null;
    if (name === null) {
      selectedWorkspace = null;
      scopeRepoIds = null;
      return;
    }
    const id = workspaceId(name);
    const r = id === undefined ? null : await api.listWorkspaceRepos(id);
    if (!r || !("ok" in r)) {
      scopeError = "That workspace's repos could not be read. The inbox still shows every repo.";
      return;
    }
    selectedWorkspace = name;
    scopeRepoIds = new Set(r.ok.map((x) => x.repo_id));
  }
  /** Reads the selected workspace's repos again, so edits made elsewhere reach the inbox; a failed read keeps the old scope. */
  async function refreshScope() {
    const name = selectedWorkspace;
    const id = name === null ? undefined : workspaceId(name);
    if (id === undefined) return;
    try {
      const r = await api.listWorkspaceRepos(id);
      if ("ok" in r && selectedWorkspace === name) scopeRepoIds = new Set(r.ok.map((x) => x.repo_id));
    } catch {
      // keep the scope already shown
    }
  }
  // Back on the inbox, the selected workspace may have gained or lost repos.
  $effect(() => {
    if (view === "inbox" && untrack(() => selectedWorkspace) !== null) void refreshScope();
  });
  /** The inbox as loaded, limited to the selected workspace's repos; counts follow the rows. */
  const scopedInbox = $derived.by(() => {
    const scope = scopeRepoIds;
    const data = $inbox.data;
    if (!scope || !data) return $inbox;
    const rows = Object.fromEntries(
      Object.entries(data.rows).map(([b, rs]) => [b, rs.filter((r) => scope.has(r.repo_id))]),
    ) as typeof data.rows;
    const tally = { needs_me: rows.NeedsMe.length, pinned: rows.Pinned.length, waiting: rows.Waiting.length, done: rows.Done.length, snoozed: rows.Snoozed?.length ?? 0 };
    return { ...$inbox, data: { ...data, rows, tally } };
  });
  /** True while the inbox shows a PR in its split view; the left rail shrinks to icons. */
  let detailOpen = $state(false);
  let palette: { show(): void } | undefined = $state();
  /** Left-rail badges from the stored tally; Inbox counts Needs me. */
  const navCounts = $derived.by(() => {
    const t = scopedInbox.data?.tally;
    return t ? { inbox: t.needs_me, pinned: t.pinned, waiting: t.waiting, done: t.done, snoozed: t.snoozed } : null;
  });
  /** Needs-me PRs per org for the sidebar, muted repos left out; the whole inbox, whatever it is filtered to. */
  const orgCounts = $derived.by(() => {
    const n: Record<string, number> = {};
    for (const r of inboxWithoutMuted(scopedInbox.data?.rows.NeedsMe ?? [], mutedRepos, (x: InboxRow) => x.repo_full_name)) {
      const org = r.repo_full_name.split("/")[0].toLowerCase();
      n[org] = (n[org] ?? 0) + 1;
    }
    return n;
  });
  /** Nothing can be in the inbox yet: no org is on, or no org has ever been synced. */
  const setupGap = $derived.by(() => {
    if (anyOrgEnabled(orgs) === false) return "no-orgs" as const;
    const t = $inbox.data?.tally;
    const empty = t && t.needs_me + t.pinned + t.waiting + t.done + t.snoozed === 0;
    return empty && scopesRead && lastFinished === null && !scopes.some((s) => s.last_success) ? ("not-synced" as const) : null;
  });
  let inboxScreen: { openPr(id: string): boolean; focusedPr(): InboxRow | undefined } | undefined = $state();
  /** U30: every PR the inbox has loaded (a PR in two buckets once), minus muted repos. */
  const paletteRows = $derived.by((): InboxRow[] => {
    const seen = new Set<string>();
    const all: InboxRow[] = [];
    for (const rs of Object.values(scopedInbox.data?.rows ?? {})) {
      for (const r of rs) if (!seen.has(r.node_id)) (seen.add(r.node_id), all.push(r));
    }
    return inboxWithoutMuted(all, mutedRepos, (r) => r.repo_full_name);
  });
  /** Enter on a PR in the palette: show the inbox and select that PR in it. */
  async function paletteOpen(row: InboxRow) {
    view = "inbox";
    await tick();
    inboxScreen?.openPr(row.node_id);
  }
  /** U30: the palette's ">" mode runs the inbox's local actions on the chosen PR. */
  const paletteActions: PaletteAction[] = [
    { id: "done", label: "Mark done", run: (r) => void paletteRun(dispositionApi.markDone(r.node_id)) },
    {
      id: "snooze",
      label: "Snooze for 1 day",
      run: (r) => void paletteRun(dispositionApi.snooze(r.node_id, new Date(Date.now() + 86_400_000).toISOString().replace(/\.\d{3}Z$/, "Z"))),
    },
    { id: "pin", label: "Pin", run: (r) => void paletteRun(dispositionApi.pin(r.node_id)) },
    { id: "unpin", label: "Unpin", run: (r) => void paletteRun(dispositionApi.unpin(r.node_id)) },
  ];
  async function paletteRun(p: Promise<unknown>) {
    try {
      await p;
      await inbox.refresh();
    } catch {
      // the inbox keeps its last list; the action can be retried
    }
  }
  async function toggleOrg(login: string, on: boolean) {
    const r = await api.setOrgEnabled(login, on);
    if ("ok" in r) orgs = (orgs ?? []).map((o) => (o.login === login ? { ...o, enabled: on } : o));
  }
  const canSync = $derived(anyOrgEnabled(orgs));
  const steps = $derived.by(() => {
    const p = ghPanel({ phase: ghPhase, result: gh, formatTime });
    const r = syncRunView(run, formatTime);
    return firstRunSteps({
      ghState: p.state,
      ghTitle: p.title,
      enabledLogins: orgView.rows.filter((o) => o.enabled && o.toggleable).map((o) => o.login),
      runPhase: run.phase,
      runResult: lastFinished?.result ?? null,
      runHeadline: r.headline,
      finishedTime: lastFinished ? safeTime(lastFinished.result?.finishedAt ?? lastFinished.doneAt, formatTime ?? localHhMm) : null,
    });
  });

  // First run (U7): when the stored list has no enabled org, open the picker.
  async function loadOrgs() {
    try {
      const r = await api.listOrgs();
      if (!("ok" in r) || !Array.isArray(r.ok)) return;
      orgs = r.ok;
      if (!wizardDone && anyOrgEnabled(r.ok) === false) wizardActive = true;
      if (anyOrgEnabled(r.ok) === false && view === "inbox" && wizardDone) view = "orgs";
    } catch {
      // unknown: leave the current view
    }
  }

  const input = $derived({ gh, scopes, events, online, run, now, formatTime });
  const pill = $derived(statusPill(input));
  const ghStatus = $derived(ghEntry(gh));
  const user = $derived(
    gh && "ok" in gh && typeof gh.ok.user === "string" ? gh.ok.user : null,
  );

  function dispatch(a: SyncRunAction) {
    run = syncRunReducer(run, a);
  }

  function push(e: SyncEventIn) {
    events = [...events, e].slice(-MAX_EVENTS);
    now = Date.now();
    dispatch({ type: e.type, payload: e.payload, at: clock() });
    if (e.type === "done" && run.phase === "done") lastFinished = run;
  }

  // R4: the gh status renders from SQLite only. loadStatus reads the stored
  // check (get_gh_status) and the sync scopes, then starts refresh_gh_status
  // in the background without awaiting it; the live result arrives as
  // gh://status. Each read settles on its own, so one failing never hides the
  // other. A thrown error becomes a typed "Unknown"; its text is dropped.
  // A failed read or refresh keeps the last status shown; it only shows a
  // code when nothing was shown yet.
  let reading = false;
  /** A load asked for while one was reading; it runs once that one ends. */
  let again = false;

  function showGh(next: GhResultIn) {
    gh = next;
    ghPhase = "done";
    now = Date.now();
  }

  function failGh(code: unknown) {
    if (gh === null) showGh({ error: typeof code === "string" ? code : "Unknown" });
  }

  function refreshGh() {
    api
      .refreshGhStatus()
      .then((r) => {
        if (!("ok" in r)) failGh("error" in r ? r.error : "Unknown");
      })
      .catch(() => failGh("Unknown"));
  }

  async function loadStatus() {
    if (reading) {
      again = true;
      return;
    }
    reading = true;
    if (gh === null) ghPhase = "loading";
    try {
      const [g, s] = await Promise.allSettled([api.getGhStatus(), api.syncStatus()]);
      if (g.status === "fulfilled" && "ok" in g.value) {
        const stored = storedGhResult(g.value.ok);
        if (stored) showGh(stored);
      } else {
        failGh(g.status === "fulfilled" && "error" in g.value ? g.value.error : "Unknown");
      }
      if (s.status === "fulfilled" && "ok" in s.value && Array.isArray(s.value.ok)) {
        scopes = s.value.ok;
        scopesRead = true;
      }
      now = Date.now();
    } finally {
      reading = false;
    }
    refreshGh();
    if (again) {
      again = false;
      await loadStatus();
    }
  }

  async function rereadOrgs() {
    try {
      const r = await api.listOrgs();
      if ("ok" in r && Array.isArray(r.ok)) orgs = r.ok;
    } catch {
      // keep the list shown
    }
  }

  function onTheme(t: ThemeChoice) {
    theme = t;
    setTheme(t);
  }

  onMount(() => {
    updater?.start();
    applyTheme(theme);
    void loadMutedRepos();
    const unlisten: Array<() => void> = [];
    let alive = true;
    const keep = (p: Promise<() => void>) =>
      p.then((u) => (alive ? unlisten.push(u) : u())).catch(() => {});
    keep(api.onSyncProgress((p) => push({ type: "progress", payload: p })));
    keep(
      api.onSyncDone((d) => {
        push({ type: "done", payload: d });
        loadStatus().catch(() => {});
        inbox.refresh().catch(() => {});
      }),
    );
    keep(
      api.onGhStatus((st) => {
        const next = storedGhResult(st);
        if (next) showGh(next);
      }),
    );
    // The picker re-reads on its own while open; this keeps the sidebar's
    // org list current when it is not.
    keep(api.onOrgsRefreshed(() => (view === "orgs" ? undefined : void rereadOrgs())));
    keep(api.onOrgsRefreshed(() => void loadAccounts()));
    loadStatus().catch(() => {});
    inbox.refresh().catch(() => {});
    const detachKeys = keymap.attach(window);
    const offGoInbox = keymap.register("go.inbox", () => (view = "inbox"));
    const offOpenWorktree = keymap.register("row.wait", () => void startOpenFlow());
    const offReview = keymap.register("row.review", startReview);
    const offNav = registerNav(keymap);
    const offHelp = keymap.register("help.open", () => (helpOpen = true));
    const offSearch = search.registerKey(keymap, openSearch);
    loadOrgs();
    void loadWorkspaces();

    const setOnline = () => (online = true);
    const setOffline = () => (online = false);
    window.addEventListener("online", setOnline);
    window.addEventListener("offline", setOffline);
    const tick = setInterval(() => {
      now = Date.now();
      dispatch({ type: "tick", at: clock(), staleMs });
    }, tickMs);

    return () => {
      alive = false;
      updater?.stop();
      unlisten.forEach((u) => u());
      offGoInbox();
      offOpenWorktree();
      offReview();
      offNav();
      offHelp();
      offSearch();
      search.dispose();
      detachKeys();
      keymap.dispose();
      window.removeEventListener("online", setOnline);
      window.removeEventListener("offline", setOffline);
      clearInterval(tick);
    };
  });
</script>

<Shell onSearch={() => { search.open(); openSearch(); }} counts={navCounts} onCommands={() => palette?.show()} workspaces={workspaceList.map((w) => w.name)} {selectedWorkspace} onSelectWorkspace={selectWorkspace} {pill} gh={ghStatus} {user} {theme} {onTheme} view={shownView} onNavigate={(v) => (view = v)} orgs={orgView.rows}
  {orgCounts}
  onSelectOrg={() => {
    if (!isPrList(view)) view = "inbox";
  }}
  savedApi={api}
  query={queryStore}
  applySavedFilter={(json) => {
    if (queryStore.loadJSON(json) && !isPrList(view)) view = "inbox";
  }}
>
  {#snippet notice()}
    {#if updater}<UpdateBanner {updater} />{/if}
  {/snippet}
  {#if showWizard}
    <Wizard
      ghOk={ghPanel({ phase: ghPhase, result: gh, formatTime }).state === "ok"}
      ghDetail={ghPanel({ phase: ghPhase, result: gh, formatTime }).title}
      orgs={(orgs ?? []).map((o) => ({ login: o.login, enabled: o.enabled }))}
      folders={wizardFolders}
      {accounts}
      onaccount={switchAccount}
      syncDone={lastFinished !== null}
      syncDetail={syncRunView(run, formatTime).headline}
      syncProgress={run.phase === "syncing" && run.total ? { done: run.done, total: run.total } : null}
      codeRoot={wizardRoot}
      pendingClones={wizardPending}
      cloneProgress={wizardCloning}
      onroot={(r) => void saveWizardRoot(r)}
      cloneFailed={wizardFailed}
      cloneStopped={wizardStopped}
      onclonepending={() => void clonePending()}
      onretryfailed={(ssh) => void clonePending(true, ssh)}
      onrecheck={() => loadStatus().catch(() => {})}
      ontoggleorg={toggleOrg}
      onscan={scanForWizard}
      onsync={() => void api.refresh().catch(() => {})}
      onfinish={finishWizard}
    />
  {:else if shownView === "status"}
    <StatusScreen
      {api}
      {gh}
      {ghPhase}
      {run}
      {formatTime}
      {canSync}
      onRecheck={() => loadStatus().catch(() => {})}
      onPickOrgs={() => (view = "orgs")}
    />
  {:else if shownView === "settings"}
    <Settings {api} {gh} {ghPhase} {formatTime} {updater} onSaved={() => void inbox.refresh().catch(() => {})}
      leaving={settingsDirty && view !== "settings"} onDirty={(d) => (settingsDirty = d)} onStay={() => (view = "settings")} />
  {:else if shownView === "repos" && mapOf}
    {#key mapOf.repo_id}
      <BranchMap {api} repo={mapOf} {now} onopen={(p) => void openFromMap(p)} onreview={reviewFromMap} onclose={() => (mapOf = null)} />
    {/key}
  {:else if shownView === "repos"}
    <Repos {api} onmap={(r) => (mapOf = r)} {accounts} onOpenSettings={() => (view = "settings")} onPickOrgs={() => (view = "orgs")} rescan={() => scanClones()} />
  {:else if shownView === "worktrees"}
    <Manager {worktrees} root={codeRoot} isClean={async () => true} onremove={removeWorktreeByPath} onscan={worktreesApi.scan ? scanWorktrees : undefined} onOpenRepos={() => (view = "repos")} onlaunch={(path, target) => void launchWorktree(path, target)} />
  {:else if shownView === "orgs"}
    <OrgPicker {api} {orgs} {steps} onOrgsChange={(o) => (orgs = o)} onOpenStatus={() => (view = "status")} />
  {:else if shownView === "workspaces"}
    {#if workspacesLoaded}
    <Workspaces
      workspaces={workspaceList.map((w) => w.name)}
      selected={selectedWorkspace}
      onselect={selectWorkspace}
      oncreate={(name) => saveWorkspace(() => api.createWorkspace(name))}
      onrename={(from, to) => {
        const id = workspaceId(from);
        return id === undefined ? Promise.resolve(WORKSPACE_ERRORS.UnknownWorkspace) : saveWorkspace(() => api.renameWorkspace(id, to));
      }}
      ondelete={(name) => {
        const id = workspaceId(name);
        return id === undefined ? Promise.resolve(WORKSPACE_ERRORS.UnknownWorkspace) : saveWorkspace(() => api.deleteWorkspace(id));
      }}
    />
    {/if}
    {#key selectedWorkspace}
    <Mute
      {api}
      workspaceId={(selectedWorkspace ? workspaceId(selectedWorkspace) : undefined) ?? MUTE_WORKSPACE_ID}
      orgs={(orgs ?? []).map((o) => o.login)}
      included={(orgs ?? []).filter((o) => o.enabled).map((o) => o.login)}
      ontoggle={toggleOrg}
      onmuted={setMutedRepos}
    />
    {/key}
    {#if scopeError}<p role="alert">{scopeError}</p>{/if}
  {:else}
    <div class="inbox-view">
    <div class="view-notices">
      <OrgFailures
        orgs={lastFinished?.result?.orgs ?? []}
        onretry={() => void api.refresh().catch(() => {})}
      />
    </div>
    <Inbox
      bind:this={inboxScreen}
      muted={mutedRepos}
      {online}
      {rateLimited}
      setup={setupGap}
      onsetup={(a) => {
        if (a === "choose-orgs") view = "orgs";
        else void api.refresh().catch(() => {});
      }}
      inbox={scopedInbox}
      {accounts}
      {keymap}
      {now}
      bucketView={inboxBucketView}
      onworktree={() => void startOpenFlow()}
      onreview={startReview}
      onsession={(s) => (session = s)}
      ongowaiting={() => (view = "Waiting")}
      onopen={() => (detailOpen = true)}
      onclose={() => (detailOpen = false)}
      loadDetail={(id) => api.getPrDetail(id)}
      loadNote={(id) => api.getPrNote(id)}
      saveNote={(id, body) => api.setPrNote(id, body)}
      loadChecklist={(id) => api.getPrChecklist(id)}
      saveChecklist={(id, items) => api.setPrChecklist(id, items)}
      actionsApi={dispositionApi}
      refreshInbox={() => inbox.refresh()}
      {search}
      {queryStore}
    />
    </div>
  {/if}
</Shell>
{#if openFlow}
  <OpenFlow
    {api}
    prId={openFlow.prId}
    plan={openFlow.plan}
    repoId={openFlow.repoId}
    repoFullName={openFlow.repoFullName}
    onready={(info, launch) => void launchWorktree(info.path, launch)}
    onclose={() => (openFlow = null)}
  />
{/if}
{#if review}
  {#key review.node_id}
    <ReviewView {api} pr={review} session={session?.id === review.node_id ? session : null} said={justSent}
      onsent={(s) => (justSent = s)} onpr={(p) => (review = p)} onclose={() => { review = null; justSent = null; }} />
  {/key}
{/if}
<Palette bind:this={palette} rows={paletteRows} {keymap} actions={paletteActions} onopen={paletteOpen} />
<KeymapHelp rows={keymap.helpRows()} open={helpOpen} onclose={() => (helpOpen = false)} />
