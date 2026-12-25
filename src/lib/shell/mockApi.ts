// Test double for the Api wrapper: no Tauri, events fired by hand.
import type { Api } from "../api";
import type { AssistantSetup, StagedNews_Serialize, MapError, RepoMap_Serialize, StackPr, Applied, FixError, ThreadNotes_Serialize, CiNotes, FindResult, RepoFile, DiffChange, MovedBlock, ReviewVerdict, SubmitError, FileDiff, ReviewData_Serialize, ReviewError, ReviewImage, ReviewMark, AccountInfo, RepoCatalogChanged, RepoCloneProgress_Deserialize, RepoCommandError, RepoOrg, RepoInfo_Serialize, ClonesError, Bucket, RepoMuteError, WorkspaceRepo, CheckGhError, ChecklistEntry, DispositionError, GhStatus_Serialize, InboxRow_Serialize, InboxTally, Org, OrgsError, OrgsRefreshed_Deserialize, PrReminder, ReminderError, SavedFilterError, SavedFilterRow, ScopeSyncStatus_Serialize, SettingsView, StoredGhStatus_Deserialize, StoredGhStatus_Serialize, SyncDone_Deserialize, SyncProgress_Deserialize, UndoToken_Serialize, RepoIgnoreError, TrayPopoverView_Serialize, WorktreeInfo_Serialize, WorktreeProgress_Deserialize, WorktreeCommandError, ConfiguredCommand, Workspace, WorkspaceError, SessionOrder, SessionPrResult } from "../bindings";

type GhR = Awaited<ReturnType<Api["checkGh"]>>;
type SsR = Awaited<ReturnType<Api["syncStatus"]>>;
type RfR = Awaited<ReturnType<Api["refresh"]>>;
type OrgsR = Awaited<ReturnType<Api["listOrgs"]>>;
type SetR = Awaited<ReturnType<Api["setOrgEnabled"]>>;
type ListR = Awaited<ReturnType<Api["inboxList"]>>;
type CountsR = Awaited<ReturnType<Api["inboxCounts"]>>;
type DetailR = Awaited<ReturnType<Api["getPrDetail"]>>;
type NoteR = Awaited<ReturnType<Api["getPrNote"]>>;
type SetNoteR = Awaited<ReturnType<Api["setPrNote"]>>;
type ChecklistR = Awaited<ReturnType<Api["getPrChecklist"]>>;
type SetChecklistR = Awaited<ReturnType<Api["setPrChecklist"]>>;
type DispositionR = { ok: UndoToken_Serialize } | { error: DispositionError | "Unknown" };
type StoredR = Awaited<ReturnType<Api["getGhStatus"]>>;
type RefreshGhR = Awaited<ReturnType<Api["refreshGhStatus"]>>;
type SetRepoMutedR = Awaited<ReturnType<Api["setRepoMuted"]>>;

export const CHECKED_AT = "2026-11-18T09:00:00Z";

/** A check_gh-shaped result as the stored check get_gh_status returns. */
export function storedFrom(g: GhR): StoredGhStatus_Serialize {
  if ("ok" in g) return { ...g.ok, checked_at: CHECKED_AT, error: null };
  const code = g.error;
  return {
    installed: false,
    authenticated: false,
    user: null,
    scopes: [],
    has_read_org: false,
    rate_limits: [],
    checked_at: CHECKED_AT,
    error: code === "Unknown" ? "Unknown" : { Code: code as CheckGhError },
  };
}

/** The mock's stored inbox: rows per bucket and the tally. */
export interface MockInbox {
  rows: Partial<Record<Bucket, InboxRow_Serialize[]>>;
  tally: InboxTally;
}

export const EMPTY_TALLY: InboxTally = { needs_me: 0, pinned: 0, waiting: 0, done: 0, snoozed: 0 };

export const GH_OK: GhStatus_Serialize = {
  installed: true,
  authenticated: true,
  user: "tosca",
  scopes: ["repo", "read:org"],
  has_read_org: true,
  rate_limits: [
    { resource: "core", remaining: 4999, limit: 5000, reset: 4_102_444_800 },
    { resource: "graphql", remaining: 4812, limit: 5000, reset: 4_102_444_800 },
  ],
};

type ReminderR<T> = { ok: T } | { error: ReminderError | "Unknown" };

export const SETTINGS_DEFAULT: SettingsView = {
  stale_days: 14,
  sync_interval_s: 300,
  sweep_interval_s: 600,
  worktree_root: "~/code",
  muted_bots: ["dependabot[bot]"],
  ignored_checks: [],
  hide_drafts: false,
  editor: "code",
  terminal: "alacritty",
};

type SettingsR = Awaited<ReturnType<Api["getSettings"]>>;
type SetSettingsR = Awaited<ReturnType<Api["setSettings"]>>;

export interface MockApi extends Api {
  /** Settings persisted by this mock across remounts. */
  settings: SettingsView;
  getSettingsImpl: () => Promise<SettingsR>;
  setSettingsImpl: (s: SettingsView) => Promise<SetSettingsR>;
  setSettingsCalls: SettingsView[];
  /** Notifications setting persisted by this mock (off by default). */
  notificationsEnabled: boolean;
  setNotificationsEnabledCalls: boolean[];
  /** Reminders persisted by this mock (pr id to UTC due time). */
  reminders: Map<string, string>;
  reminderImpl: (action: string, prId: string, dueAt?: string) => Promise<ReminderR<null | string | PrReminder[]>>;
  /** Saved filters persisted by this mock (the `saved_filter` table). */
  savedFilters: SavedFilterRow[];
  /** Override to fail or delay list_saved_filters. */
  listSavedFiltersImpl: () => Promise<{ ok: SavedFilterRow[] } | { error: SavedFilterError | "Unknown" }>;
  /** Override to fail save_saved_filter; the default upserts by name into savedFilters. */
  saveSavedFilterImpl: (name: string, queryJson: string) => Promise<{ ok: number } | { error: SavedFilterError | "Unknown" }>;
  /** Override to fail remove_saved_filter; the default deletes from savedFilters. */
  removeSavedFilterImpl: (id: number) => Promise<{ ok: null } | { error: SavedFilterError | "Unknown" }>;
  /** Override to control plan_review_session; the default plans nothing. */
  planReviewSessionImpl: (budgetMinutes: number, order: SessionOrder) => Promise<Awaited<ReturnType<Api["planReviewSession"]>>>;
  planReviewSessionCalls: Array<[number, SessionOrder]>;
  /** Every record_review_session(sessionId, results) call. */
  recordReviewSessionCalls: Array<[string, SessionPrResult[]]>;
  /** What trayPopoverView resolves to (N9). */
  trayView: TrayPopoverView_Serialize;
  /** Override to control open_worktree; the default resolves with a worktree at path "/wt/<pr id>". */
  openWorktreeImpl: (prId: string) => Promise<{ ok: WorktreeInfo_Serialize } | { error: WorktreeCommandError | "Unknown" }>;
  openWorktreeCalls: string[];
  /** What openReview answers; the default is a repo without a clone. */
  openReviewImpl: (prId: string) => Promise<{ ok: ReviewData_Serialize } | { error: ReviewError | "Unknown" }>;
  reviewFileImpl: (oldBlob: string | null, newBlob: string | null, ignoreWhitespace: boolean) => Promise<{ ok: FileDiff } | { error: ReviewError | "Unknown" }>;
  reviewImageImpl: (path: string, blob: string) => Promise<{ ok: ReviewImage } | { error: ReviewError | "Unknown" }>;
  /** What repoMap answers: nothing on it. */
  repoMapImpl: (repoId: number) => Promise<{ ok: RepoMap_Serialize } | { error: MapError | "Unknown" }>;
  /** What refreshRepoMap answers; the same map by default. */
  refreshMapImpl: (repoId: number) => Promise<{ ok: RepoMap_Serialize } | { error: MapError | "Unknown" }>;
  mapRefreshes: number[];
  /** What prStack answers: no stack. */
  stack: StackPr[];
  /** What fullThreads answers; the default leaves the stored ones as they are. */
  full: ThreadNotes_Serialize[];
  /** Every applySuggestion, openInEditor and setThreadDone call. */
  fixCalls: unknown[][];
  applyImpl: () => Promise<{ ok: Applied } | { error: FixError | "Unknown" }>;
  /** Every findInRepo(text, word) call, and what it and repoFile answer. */
  findCalls: Array<[string, boolean]>;
  found: FindResult;
  repoFileImpl: (path: string) => Promise<{ ok: RepoFile } | { error: ReviewError | "Unknown" }>;
  /** What ciNotes answers: no failing checks. */
  ci: CiNotes | null;
  /** What movedCode answers: nothing moved. */
  moved: MovedBlock[];
  /** Where comments fit; by default everywhere. */
  commentHunksImpl: () => Promise<{ ok: DiffChange[] } | { error: ReviewError | "Unknown" }>;
  /** Every change to a waiting comment or the summary, in order. */
  draftCalls: unknown[][];
  staged: StagedNews_Serialize;
  assistant: AssistantSetup;
  /** Every sendReply, sendComment, askAgain, markTalkSeen and resolveThread call; talkImpl answers them. */
  talkCalls: unknown[][];
  talkImpl: () => Promise<{ ok: null } | { error: SubmitError | "Unknown" }>;
  submitReviewCalls: Array<[string, string, ReviewVerdict, boolean]>;
  submitReviewImpl: () => Promise<{ ok: null } | { error: SubmitError | "Unknown" }>;
  /** Every setFileViewed(prId, path, blob) and setReviewed(prId, mark) call. */
  setFileViewedCalls: Array<[string, string, string | null]>;
  setReviewedCalls: Array<[string, ReviewMark | null]>;
  /** Every launchWorktree(path, target) call. */
  launchWorktreeCalls: Array<[string, ConfiguredCommand]>;
  /** Every setRepoLocalPath(repoId, path) call; setRepoLocalPathImpl can fail it. */
  setRepoLocalPathCalls: Array<[number, string]>;
  setRepoLocalPathImpl: (repoId: number, path: string) => Promise<{ ok: null } | { error: ClonesError | "Unknown" }>;
  cancelOpenWorktreeCalls: string[];
  emitWorktreeProgress(p: WorktreeProgress_Deserialize): void;
  repos: RepoInfo_Serialize[];
  /** What listRepoOrgs answers; null reads the mock\'s orgs, all loaded. */
  repoOrgs: RepoOrg[] | null;
  refreshRepoCatalogCalls: boolean[];
  emitRepoCatalog(e: RepoCatalogChanged): void;
  cloneRepoCalls: number[];
  /** The repo ids cloned over SSH (the default). */
  cloneRepoSshCalls: number[];
  /** The repo ids cloned over HTTPS. */
  cloneRepoHttpsCalls: number[];
  cancelCloneRepoCalls: number[];
  /** What cloneRepo resolves to; the default maps the repo to its clone target. */
  cloneRepoImpl: (repoId: number) => Promise<{ ok: string } | { error: RepoCommandError | "Unknown" }>;
  emitRepoClone(p: RepoCloneProgress_Deserialize): void;
  /** Workspaces stored by this mock; create, rename and delete change it. */
  workspaces: Workspace[];
  createWorkspaceCalls: string[];
  renameWorkspaceCalls: Array<[number, string]>;
  deleteWorkspaceCalls: number[];
  setRepoIgnoredCalls: Array<[number, boolean]>;
  /** Override to fail set_repo_ignored. */
  setRepoIgnoredImpl: (repoId: number, ignored: boolean) => Promise<{ ok: null } | { error: RepoIgnoreError | "Unknown" }>;
  gh: GhR;
  status: SsR;
  /** What refresh() resolves to; replace with a function to control timing. */
  refreshImpl: () => Promise<RfR>;
  emitProgress(p: SyncProgress_Deserialize): void;
  emitDone(d: SyncDone_Deserialize): void;
  /** The mock's "database": survives remounts that reuse this mock. */
  db: Org[];
  /** Orgs GitHub would return to refreshOrgs (new ones stored disabled). */
  remoteOrgs: string[];
  /** Override to fail or delay org commands. */
  listOrgsImpl: () => Promise<OrgsR>;
  refreshOrgsImpl: () => Promise<OrgsR>;
  setOrgEnabledImpl: (login: string, enabled: boolean) => Promise<SetR>;
  /** The mock's signed-in accounts. */
  accounts: AccountInfo[];
  accountCalls: Array<["enable" | "disable", string] | ["org", string, string]>;
  /** The mock's workspace repos with their stored mute, as list_workspace_repos reads them. */
  workspaceRepos: WorkspaceRepo[];
  /** Repos by workspace id; a workspace not listed here gets workspaceRepos. */
  workspaceReposById: Record<number, WorkspaceRepo[]>;
  setRepoMutedImpl: (repoId: number, muted: boolean) => Promise<SetRepoMutedR>;
  /** The stored inbox the default inbox commands read. */
  inbox: MockInbox;
  /** Override to fail or delay the inbox commands. */
  inboxListImpl: (bucket: Bucket, repoId: number | null) => Promise<ListR>;
  inboxCountsImpl: () => Promise<CountsR>;
  /** What getPrDetail answers; NotFound by default. */
  getPrDetailImpl: (prId: string) => Promise<DetailR>;
  /** Private review values persisted by this mock across component remounts. */
  notes: Map<string, string>;
  checklists: Map<string, ChecklistEntry[]>;
  getPrNoteImpl: (prId: string) => Promise<NoteR>;
  setPrNoteImpl: (prId: string, body: string) => Promise<SetNoteR>;
  getPrChecklistImpl: (prId: string) => Promise<ChecklistR>;
  setPrChecklistImpl: (prId: string, items: ChecklistEntry[]) => Promise<SetChecklistR>;
  dispositionImpl: (action: string, prId: string, until?: string, token?: UndoToken_Serialize) => Promise<DispositionR>;
  /**
   * What get_gh_status reads. By default the stored check is whatever
   * checkGh (the mock's `gh`, or a test's override of checkGh) returns, so
   * a test that sets `gh` sets what is stored; a thrown checkGh throws here.
   */
  getGhStatusImpl: () => Promise<StoredR>;
  /** What refresh_gh_status answers; it starts nothing by default. */
  refreshGhStatusImpl: () => Promise<RefreshGhR>;
  emitGhStatus(s: StoredGhStatus_Deserialize): void;
  emitOrgsRefreshed(r: OrgsRefreshed_Deserialize): void;
  /** When true (default), a successful refreshOrgs announces orgs://refreshed ok. */
  autoOrgsRefreshed: boolean;
  calls: {
    checkGh: number;
    syncStatus: number;
    refresh: number;
    listOrgs: number;
    refreshOrgs: number;
    setOrgEnabled: Array<[string, boolean]>;
    inboxList: Array<[Bucket, number | null]>;
    inboxCounts: number;
    getPrDetail: string[];
    getPrNote: string[];
    setPrNote: Array<[string, string]>;
    getPrChecklist: string[];
    setPrChecklist: Array<[string, ChecklistEntry[]]>;
    markDone: string[];
    snooze: Array<[string, string]>;
    unsnooze: string[];
    pin: string[];
    unpin: string[];
    undo: UndoToken_Serialize[];
    setPrReminder: Array<[string, string]>;
    clearPrReminder: string[];
    getPrReminder: string[];
    listPrReminders: number;
    getGhStatus: number;
    refreshGhStatus: number;
    listWorkspaceRepos: number[];
    setRepoMuted: Array<[number, boolean]>;
    listSavedFilters: number;
    saveSavedFilter: Array<[string, string]>;
    removeSavedFilter: number[];
  };
}

/** Default stored orgs: one enabled, so the app does not open first-run. */
export const ORGS_DEFAULT: Org[] = [{ login: "acme", enabled: true, personal: false }];

export function mockApi(
  gh: GhR = { ok: GH_OK },
  rows: ScopeSyncStatus_Serialize[] = [],
  orgs: Org[] = ORGS_DEFAULT,
): MockApi {
  const progressCbs: Array<(p: SyncProgress_Deserialize) => void> = [];
  const doneCbs: Array<(d: SyncDone_Deserialize) => void> = [];
  const ghCbs: Array<(s: StoredGhStatus_Deserialize) => void> = [];
  const repoCloneCbs: Array<(p: RepoCloneProgress_Deserialize) => void> = [];
  const catalogCbs: Array<(e: RepoCatalogChanged) => void> = [];
  const worktreeCbs: Array<(p: WorktreeProgress_Deserialize) => void> = [];
  const orgsCbs: Array<(r: OrgsRefreshed_Deserialize) => void> = [];
  const m: MockApi = {
    gh,
    settings: { ...SETTINGS_DEFAULT, muted_bots: [...SETTINGS_DEFAULT.muted_bots] },
    setSettingsCalls: [],
    notificationsEnabled: false,
    setNotificationsEnabledCalls: [],
    async getNotificationsEnabled() {
      return { ok: m.notificationsEnabled };
    },
    async setNotificationsEnabled(enabled) {
      m.setNotificationsEnabledCalls.push(enabled);
      m.notificationsEnabled = enabled;
      return { ok: null };
    },
    getSettingsImpl: async () => ({ ok: { ...m.settings, muted_bots: [...m.settings.muted_bots] } }),
    setSettingsImpl: async (s) => {
      m.settings = { ...s, muted_bots: [...s.muted_bots] };
      return { ok: null };
    },
    async getSettings() {
      return m.getSettingsImpl();
    },
    async setSettings(s) {
      const copy = { ...s, muted_bots: [...s.muted_bots] };
      m.setSettingsCalls.push(copy);
      return m.setSettingsImpl(copy);
    },
    status: { ok: rows },
    calls: { checkGh: 0, syncStatus: 0, refresh: 0, listOrgs: 0, refreshOrgs: 0, setOrgEnabled: [], inboxList: [], inboxCounts: 0, getPrDetail: [], getPrNote: [], setPrNote: [], getPrChecklist: [], setPrChecklist: [], markDone: [], snooze: [], unsnooze: [], pin: [], unpin: [], undo: [], setPrReminder: [], clearPrReminder: [], getPrReminder: [], listPrReminders: 0, getGhStatus: 0, refreshGhStatus: 0, listSavedFilters: 0, saveSavedFilter: [], removeSavedFilter: [], listWorkspaceRepos: [], setRepoMuted: [] },
    workspaceRepos: [],
    workspaceReposById: {},
    setRepoMutedImpl: async (repoId, muted) => {
      const hit = m.workspaceRepos.find((r) => r.repo_id === repoId);
      if (!hit) return { error: "UnknownRepo" as RepoMuteError };
      hit.muted = muted;
      return { ok: null };
    },
    async listWorkspaceRepos(workspaceId) {
      m.calls.listWorkspaceRepos.push(workspaceId);
      return { ok: (m.workspaceReposById[workspaceId] ?? m.workspaceRepos).map((r) => ({ ...r })) };
    },
    async setRepoMuted(repoId, muted) {
      m.calls.setRepoMuted.push([repoId, muted]);
      return m.setRepoMutedImpl(repoId, muted);
    },
    inbox: { rows: {}, tally: { ...EMPTY_TALLY } },
    // Like v_inbox: a row of a muted repo is not in the list.
    inboxListImpl: async (bucket) => {
      const muted = new Set(m.workspaceRepos.filter((r) => r.muted).map((r) => r.full_name.toLowerCase()));
      return { ok: (m.inbox.rows[bucket] ?? []).filter((r) => !muted.has(r.repo_full_name.toLowerCase())).map((r) => ({ ...r })) };
    },
    inboxCountsImpl: async () => ({ ok: { ...m.inbox.tally } }),
    planReviewSessionImpl: async (budget) => ({ ok: { budget_min: budget, speed: 1, planned_min: 0, items: [], left_out: [] } }),
    planReviewSessionCalls: [],
    recordReviewSessionCalls: [],
    async planReviewSession(budget, order) {
      m.planReviewSessionCalls.push([budget, order]);
      return m.planReviewSessionImpl(budget, order);
    },
    async recordReviewSession(sessionId, results) {
      m.recordReviewSessionCalls.push([sessionId, results]);
      return { ok: null };
    },
    async inboxList(bucket, repoId) {
      m.calls.inboxList.push([bucket, repoId]);
      return m.inboxListImpl(bucket, repoId);
    },
    async inboxCounts() {
      m.calls.inboxCounts++;
      return m.inboxCountsImpl();
    },
    getPrDetailImpl: async () => ({ error: "NotFound" }),
    notes: new Map(),
    checklists: new Map(),
    getPrNoteImpl: async (prId) => ({ ok: m.notes.get(prId) ?? null }),
    setPrNoteImpl: async (prId, body) => {
      if (body === "") m.notes.delete(prId);
      else m.notes.set(prId, body);
      return { ok: null };
    },
    getPrChecklistImpl: async (prId) => ({ ok: (m.checklists.get(prId) ?? []).map((item) => ({ ...item })) }),
    setPrChecklistImpl: async (prId, items) => {
      m.checklists.set(prId, items.map((item) => ({ ...item })));
      return { ok: null };
    },
    async getPrDetail(prId) {
      m.calls.getPrDetail.push(prId);
      return m.getPrDetailImpl(prId);
    },
    async getPrNote(prId) {
      m.calls.getPrNote.push(prId);
      return m.getPrNoteImpl(prId);
    },
    async setPrNote(prId, body) {
      m.calls.setPrNote.push([prId, body]);
      return m.setPrNoteImpl(prId, body);
    },
    async getPrChecklist(prId) {
      m.calls.getPrChecklist.push(prId);
      return m.getPrChecklistImpl(prId);
    },
    async setPrChecklist(prId, items) {
      const copy = items.map((item) => ({ ...item }));
      m.calls.setPrChecklist.push([prId, copy]);
      return m.setPrChecklistImpl(prId, copy);
    },
    dispositionImpl: async (_action, prId) => ({
      ok: { pr_id: prId, disposition: "INBOX", pinned: false, done_at: null, snoozed_until: null, handled_until: null },
    }),
    async markDone(prId) {
      m.calls.markDone.push(prId);
      return m.dispositionImpl("markDone", prId);
    },
    async snooze(prId, until) {
      m.calls.snooze.push([prId, until]);
      return m.dispositionImpl("snooze", prId, until);
    },
    async unsnooze(prId) {
      m.calls.unsnooze.push(prId);
      return m.dispositionImpl("unsnooze", prId);
    },
    async pin(prId) {
      m.calls.pin.push(prId);
      return m.dispositionImpl("pin", prId);
    },
    async unpin(prId) {
      m.calls.unpin.push(prId);
      return m.dispositionImpl("unpin", prId);
    },
    async undo(token) {
      m.calls.undo.push(token);
      return m.dispositionImpl("undo", token.pr_id, undefined, token);
    },
    reminders: new Map(),
    reminderImpl: async (action, prId, dueAt) => {
      if (action === "set") m.reminders.set(prId, dueAt as string);
      if (action === "clear") m.reminders.delete(prId);
      if (action === "get") return { ok: m.reminders.get(prId) ?? null };
      if (action === "list") return { ok: [...m.reminders].map(([pr_id, due_at]) => ({ pr_id, due_at })) };
      return { ok: null };
    },
    async setPrReminder(prId, dueAt) {
      m.calls.setPrReminder.push([prId, dueAt]);
      return (await m.reminderImpl("set", prId, dueAt)) as ReminderR<null>;
    },
    async clearPrReminder(prId) {
      m.calls.clearPrReminder.push(prId);
      return (await m.reminderImpl("clear", prId)) as ReminderR<null>;
    },
    async getPrReminder(prId) {
      m.calls.getPrReminder.push(prId);
      return (await m.reminderImpl("get", prId)) as ReminderR<string | null>;
    },
    async listPrReminders() {
      m.calls.listPrReminders++;
      return (await m.reminderImpl("list", "")) as ReminderR<PrReminder[]>;
    },
    savedFilters: [],
    listSavedFiltersImpl: async () => ({ ok: m.savedFilters.map((r) => ({ ...r })) }),
    async listSavedFilters() {
      m.calls.listSavedFilters++;
      return m.listSavedFiltersImpl();
    },
    saveSavedFilterImpl: async (name, queryJson) => {
      const found = m.savedFilters.find((r) => r.name === name);
      if (found) {
        found.query_json = queryJson;
        return { ok: found.id };
      }
      const id = m.savedFilters.reduce((n, r) => Math.max(n, r.id), 0) + 1;
      m.savedFilters.push({ id, name, query_json: queryJson });
      return { ok: id };
    },
    async saveSavedFilter(name, queryJson) {
      m.calls.saveSavedFilter.push([name, queryJson]);
      return m.saveSavedFilterImpl(name, queryJson);
    },
    removeSavedFilterImpl: async (id) => {
      const i = m.savedFilters.findIndex((r) => r.id === id);
      if (i < 0) return { error: "NotFound" };
      m.savedFilters.splice(i, 1);
      return { ok: null };
    },
    async removeSavedFilter(id) {
      m.calls.removeSavedFilter.push(id);
      return m.removeSavedFilterImpl(id);
    },
    db: orgs.map((o) => ({ ...o })),
    remoteOrgs: [],
    listOrgsImpl: async () => ({ ok: m.db.map((o) => ({ ...o })) }),
    refreshOrgsImpl: async () => {
      for (const login of m.remoteOrgs) {
        if (!m.db.some((o) => o.login.toLowerCase() === login.toLowerCase())) m.db.push({ login, enabled: false, personal: false });
      }
      return { ok: m.db.map((o) => ({ ...o })) };
    },
    accounts: [],
    accountCalls: [],
    setOrgEnabledImpl: async (login, enabled) => {
      const hit = m.db.filter((o) => o.login.toLowerCase() === login.toLowerCase());
      if (hit.length === 0) return { error: "UnknownOrg" as OrgsError };
      if (hit.length > 1) return { error: "AmbiguousOrg" as OrgsError };
      hit[0].enabled = enabled;
      return { ok: null };
    },
    async listOrgs() {
      m.calls.listOrgs++;
      return m.listOrgsImpl();
    },
    async refreshOrgs() {
      m.calls.refreshOrgs++;
      const r = await m.refreshOrgsImpl();
      if (m.autoOrgsRefreshed && "ok" in r) queueMicrotask(() => m.emitOrgsRefreshed({ ok: true, error: null }));
      return r;
    },
    autoOrgsRefreshed: true,
    getGhStatusImpl: async () => ({ ok: storedFrom(await m.checkGh()) }),
    refreshGhStatusImpl: async () => ({ ok: null }),
    async getGhStatus() {
      m.calls.getGhStatus++;
      return m.getGhStatusImpl();
    },
    async refreshGhStatus() {
      m.calls.refreshGhStatus++;
      return m.refreshGhStatusImpl();
    },
    async onGhStatus(cb) {
      ghCbs.push(cb);
      return () => ghCbs.splice(ghCbs.indexOf(cb), 1);
    },
    async onOrgsRefreshed(cb) {
      orgsCbs.push(cb);
      return () => orgsCbs.splice(orgsCbs.indexOf(cb), 1);
    },
    emitGhStatus: (s) => [...ghCbs].forEach((cb) => cb(s)),
    emitOrgsRefreshed: (r) => [...orgsCbs].forEach((cb) => cb(r)),
    async listAccounts() {
      return { ok: m.accounts.map((a) => ({ ...a })) };
    },
    async setAccountEnabled(login, enabled) {
      m.accountCalls.push([enabled ? "enable" : "disable", login]);
      const a = m.accounts.find((x) => x.login === login);
      if (!a) return { error: "NotAuthenticated" };
      a.enabled = enabled;
      return { ok: null };
    },
    async setOrgAccount(org, account) {
      m.accountCalls.push(["org", org, account]);
      for (const a of m.accounts) a.orgs = a.orgs.filter((o) => o !== org);
      m.accounts.find((x) => x.login === account)?.orgs.push(org);
      return { ok: null };
    },
    async setOrgEnabled(login, enabled) {
      m.calls.setOrgEnabled.push([login, enabled]);
      return m.setOrgEnabledImpl(login, enabled);
    },
    refreshImpl: async () => ({ ok: "Started" }),
    async checkGh() {
      m.calls.checkGh++;
      return m.gh;
    },
    async syncStatus() {
      m.calls.syncStatus++;
      return m.status;
    },
    async refresh() {
      m.calls.refresh++;
      return m.refreshImpl();
    },
    setRepoIgnoredCalls: [],
    setRepoIgnoredImpl: async () => ({ ok: null }),
    async setRepoIgnored(repoId, ignored) {
      m.setRepoIgnoredCalls.push([repoId, ignored]);
      const r = await m.setRepoIgnoredImpl(repoId, ignored);
      if ("ok" in r) {
        for (const list of [m.workspaceRepos, ...Object.values(m.workspaceReposById)]) {
          for (const repo of list) if (repo.repo_id === repoId) repo.ignored = ignored;
        }
      }
      return r;
    },
    trayView: { needs_me: 0, rows: [] },
    async trayPopoverView() {
      return { ok: m.trayView };
    },
    openWorktreeCalls: [],
    openReviewImpl: async () => ({ error: "NotCloned" }),
    reviewFileImpl: async () => ({ ok: "Binary" }),
    reviewImageImpl: async () => ({ ok: "Lfs" }),
    setFileViewedCalls: [],
    setReviewedCalls: [],
    commentHunksImpl: async () => ({ ok: [{ old_start: 0, old_count: 9999, new_start: 0, new_count: 9999 }] }),
    draftCalls: [],
    repoMapImpl: async () => ({ ok: { default_branch: "main", cloned: false, fetched_at: null, branches: [], in_main: 0, more: 0 } }),
    refreshMapImpl: (id) => m.repoMapImpl(id),
    mapRefreshes: [],
    repoMap: (id) => m.repoMapImpl(id),
    async refreshRepoMap(id) {
      m.mapRefreshes.push(id);
      return m.refreshMapImpl(id);
    },
    stack: [],
    prStack: async () => ({ ok: m.stack }),
    full: [],
    fixCalls: [],
    applyImpl: async () => ({ error: "NoWorktree" }),
    fullThreads: async () => ({ ok: m.full }),
    async applySuggestion(prId, commentId) {
      m.fixCalls.push(["apply", prId, commentId]);
      return m.applyImpl();
    },
    async openInEditor(prId, path, line) {
      m.fixCalls.push(["editor", prId, path, line]);
      return { ok: null };
    },
    async setThreadDone(prId, threadId, done) {
      m.fixCalls.push(["done", prId, threadId, done]);
      return { ok: null };
    },
    findCalls: [],
    found: { hits: [], files: [], more: false },
    async findInRepo(_prId, text, word) {
      m.findCalls.push([text, word]);
      return { ok: m.found };
    },
    repoFileImpl: async () => ({ ok: { Text: "" } }),
    repoFile: (_prId, path) => m.repoFileImpl(path),
    ci: null,
    ciNotes: async () => ({ ok: m.ci }),
    moved: [],
    movedCode: async () => ({ ok: m.moved }),
    talkCalls: [],
    talkImpl: async () => ({ ok: null }),
    async sendReply(prId, threadId, body) {
      m.talkCalls.push(["reply", prId, threadId, body]);
      return m.talkImpl();
    },
    async sendComment(prId, body) {
      m.talkCalls.push(["comment", prId, body]);
      return m.talkImpl();
    },
    async askAgain(prId, login) {
      m.talkCalls.push(["ask", prId, login]);
      return m.talkImpl();
    },
    async markTalkSeen(prId, threadId, at) {
      m.talkCalls.push(["seen", prId, threadId, at]);
    },
    async resolveThread(prId, threadId, resolved) {
      m.talkCalls.push(["resolve", prId, threadId, resolved]);
      return m.talkImpl();
    },
    async setDraftPrivate(prId, id, on) {
      m.draftCalls.push(["private", prId, id, on]);
      return { ok: null };
    },
    submitReviewCalls: [],
    submitReviewImpl: async () => ({ ok: null }),
    commentHunks: () => m.commentHunksImpl(),
    async addReviewDraft(prId, d) {
      m.draftCalls.push(["add", prId, d]);
      return { ok: { id: 100 + m.draftCalls.length, path: d.path, anchor: d.anchor, body: d.body, placed: true, reply_to: d.reply_to, private: d.private, staged_by: null } };
    },
    staged: "Same",
    async stagedNews() {
      return { ok: m.staged };
    },
    assistant: { enabled: false, program: "/usr/bin/octoloco", config: JSON.stringify({ mcpServers: { octoloco: { args: ["mcp"], command: "/usr/bin/octoloco" } } }, null, 2) },
    async assistantSetup() {
      return { ok: { ...m.assistant } };
    },
    async setAssistantEnabled(on) {
      m.assistant.enabled = on;
      return { ok: null };
    },
    async updateReviewDraft(prId, id, body, onFile) {
      m.draftCalls.push(["update", prId, id, body, onFile]);
      return { ok: null };
    },
    async deleteReviewDraft(prId, id) {
      m.draftCalls.push(["delete", prId, id]);
      return { ok: null };
    },
    async setReviewSummary(prId, body) {
      m.draftCalls.push(["summary", prId, body]);
      return { ok: null };
    },
    async submitReview(prId, head, verdict, anyway) {
      m.submitReviewCalls.push([prId, head, verdict, anyway]);
      return m.submitReviewImpl();
    },
    openReview: (prId) => m.openReviewImpl(prId),
    reviewFile: (_prId, oldBlob, newBlob, ws) => m.reviewFileImpl(oldBlob, newBlob, ws),
    reviewImage: (_prId, path, blob) => m.reviewImageImpl(path, blob),
    async setFileViewed(prId, path, blob) {
      m.setFileViewedCalls.push([prId, path, blob]);
      return { ok: null };
    },
    async setReviewed(prId, mark) {
      m.setReviewedCalls.push([prId, mark]);
      return { ok: null };
    },
    launchWorktreeCalls: [],
    setRepoLocalPathCalls: [],
    setRepoLocalPathImpl: async () => ({ ok: null }),
    async setRepoLocalPath(repoId, path) {
      m.setRepoLocalPathCalls.push([repoId, path]);
      return m.setRepoLocalPathImpl(repoId, path);
    },
    cancelOpenWorktreeCalls: [],
    openWorktreeImpl: async (prId) => ({
      ok: { id: 1, pr_id: prId, path: `/wt/${prId}`, branch: "octoloco/pr-1", head_sha: "abc", created_at: CHECKED_AT, pr_closed: false, managed: true, repo: "acme/web", contributed: false },
    }),
    async openWorktree(prId) {
      m.openWorktreeCalls.push(prId);
      return m.openWorktreeImpl(prId);
    },
    async launchWorktree(path, target) {
      m.launchWorktreeCalls.push([path, target]);
      return { ok: null };
    },
    async cancelOpenWorktree(prId) {
      m.cancelOpenWorktreeCalls.push(prId);
      return { ok: null };
    },
    async onWorktreeProgress(cb) {
      worktreeCbs.push(cb);
      return () => worktreeCbs.splice(worktreeCbs.indexOf(cb), 1);
    },
    emitWorktreeProgress: (p) => worktreeCbs.forEach((cb) => cb(p)),
    repos: [],
    repoOrgs: null,
    refreshRepoCatalogCalls: [],
    cloneRepoCalls: [],
    cloneRepoSshCalls: [],
    cloneRepoHttpsCalls: [],
    cancelCloneRepoCalls: [],
    cloneRepoImpl: async (repoId) => {
      const r = m.repos.find((x) => x.repo_id === repoId);
      if (!r) return { error: "UnknownRepo" };
      r.local_path = r.clone_target;
      return { ok: r.clone_target };
    },
    async listRepos() {
      return { ok: m.repos.map((r) => ({ ...r })) };
    },
    async listRepoOrgs() {
      return { ok: m.repoOrgs ?? m.db.map((o) => ({ login: o.login, enabled: o.enabled, status: "Loaded" as const, error: null })) };
    },
    async refreshRepoCatalog(force) {
      m.refreshRepoCatalogCalls.push(force);
      return { ok: null };
    },
    async onRepoCatalog(cb) {
      catalogCbs.push(cb);
      return () => catalogCbs.splice(catalogCbs.indexOf(cb), 1);
    },
    emitRepoCatalog: (e) => [...catalogCbs].forEach((cb) => cb(e)),
    async cloneRepo(repoId, ssh = true) {
      m.cloneRepoCalls.push(repoId);
      (ssh ? m.cloneRepoSshCalls : m.cloneRepoHttpsCalls).push(repoId);
      return m.cloneRepoImpl(repoId);
    },
    async cancelCloneRepo(repoId) {
      m.cancelCloneRepoCalls.push(repoId);
      return { ok: null };
    },
    async onRepoClone(cb) {
      repoCloneCbs.push(cb);
      return () => repoCloneCbs.splice(repoCloneCbs.indexOf(cb), 1);
    },
    emitRepoClone: (p) => repoCloneCbs.forEach((cb) => cb(p)),
    workspaces: [],
    createWorkspaceCalls: [],
    renameWorkspaceCalls: [],
    deleteWorkspaceCalls: [],
    async listWorkspaces() {
      return { ok: m.workspaces.map((w) => ({ ...w })) };
    },
    async createWorkspace(name) {
      m.createWorkspaceCalls.push(name);
      if (m.workspaces.some((w) => w.name.toLowerCase() === name.toLowerCase())) return { error: "InvalidName" as WorkspaceError };
      const id = Math.max(0, ...m.workspaces.map((w) => w.id)) + 1;
      m.workspaces.push({ id, name });
      return { ok: id };
    },
    async renameWorkspace(id, name) {
      m.renameWorkspaceCalls.push([id, name]);
      const w = m.workspaces.find((x) => x.id === id);
      if (!w) return { error: "UnknownWorkspace" as WorkspaceError };
      w.name = name;
      return { ok: null };
    },
    async deleteWorkspace(id) {
      m.deleteWorkspaceCalls.push(id);
      if (!m.workspaces.some((x) => x.id === id)) return { error: "UnknownWorkspace" as WorkspaceError };
      m.workspaces = m.workspaces.filter((x) => x.id !== id);
      return { ok: null };
    },
    async onSyncProgress(cb) {
      progressCbs.push(cb);
      return () => progressCbs.splice(progressCbs.indexOf(cb), 1);
    },
    async onSyncDone(cb) {
      doneCbs.push(cb);
      return () => doneCbs.splice(doneCbs.indexOf(cb), 1);
    },
    emitProgress: (p) => progressCbs.forEach((cb) => cb(p)),
    emitDone: (d) => doneCbs.forEach((cb) => cb(d)),
  };
  return m;
}
