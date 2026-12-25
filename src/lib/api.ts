// Thin wrapper over the generated Tauri bindings. Components take an `Api`
// so tests can pass a mock; nothing here decides anything. Failed commands
// come back as typed codes only ("Unknown" for anything else), never as raw
// backend text.
import {
  commands,
  events,
  type Bucket,
  type CheckGhError,
  type ChecklistEntry,
  type DetailError,
  type DispositionError,
  type InboxError,
  type InboxRow_Serialize,
  type InboxTally,
  type SessionOrder,
  type SessionPlan,
  type SessionPrResult,
  type LocalReviewError,
  type RepoIgnoreError,
  type RepoMuteError,
  type WorkspaceRepo,
  type GhStatus_Serialize,
  type GhStatusReadError,
  type OrgsRefreshed_Deserialize,
  type PrReminder,
  type ReminderError,
  type StoredGhStatus_Deserialize,
  type StoredGhStatus_Serialize,
  type Org,
  type PrDetailView_Serialize,
  type AccountInfo,
  type OrgsError,
  type SavedFilterError,
  type SavedFilterRow,
  type ScopeSyncStatus_Serialize,
  type SettingsError,
  type SettingsView,
  type SyncDone_Deserialize,
  type SyncProgress_Deserialize,
  type SyncStatusError,
  type TriggerOutcome,
  type TrayPopoverView_Serialize,
  type UndoToken_Serialize,
  type ClonesError,
  type ConfiguredCommand,
  type LaunchError,
  type WorktreeCommandError,
  type DiffChange,
  type DraftInput_Serialize,
  type FileDiff,
  type AssistantError,
  type AssistantSetup,
  type StagedNews_Serialize,
  type ReviewDraft_Serialize,
  type Applied,
  type CiNotes,
  type MapError,
  type RepoMap_Serialize,
  type StackPr,
  type FixError,
  type ThreadNotes_Serialize,
  type FindResult,
  type RepoFile,
  type MovedBlock,
  type ReviewVerdict,
  type SubmitError,
  type ReviewData_Serialize,
  type ReviewError,
  type ReviewImage,
  type ReviewMark,
  type WorktreeInfo_Serialize,
  type WorktreeProgress_Deserialize,
  type Workspace,
  type WorkspaceError,
  type RepoCloneProgress_Deserialize,
  type RepoCommandError,
  type RepoCatalogChanged,
  type RepoInfo_Serialize,
  type RepoOrg,
} from "./bindings";

export type Result<T, E> = { ok: T } | { error: E | "Unknown" };
export type Unlisten = () => void;

export interface Api {
  checkGh(): Promise<Result<GhStatus_Serialize, CheckGhError>>;
  syncStatus(): Promise<Result<ScopeSyncStatus_Serialize[], SyncStatusError>>;
  /** The last stored gh check from SQLite (never starts gh); null until one is stored. */
  getGhStatus(): Promise<Result<StoredGhStatus_Serialize | null, GhStatusReadError>>;
  /** Starts a gh check in the background and returns at once; the result arrives as gh://status. */
  refreshGhStatus(): Promise<Result<null, never>>;
  /** gh://status: a background gh check finished; the payload is the stored status. */
  onGhStatus(cb: (s: StoredGhStatus_Deserialize) => void): Promise<Unlisten>;
  /** orgs://refreshed: a background org refresh finished; re-read list_orgs. */
  onOrgsRefreshed(cb: (r: OrgsRefreshed_Deserialize) => void): Promise<Unlisten>;
  /** Starts one sync now; refusals are outcomes, not errors. */
  refresh(): Promise<Result<TriggerOutcome, never>>;
  /** Stored orgs, from the local database only. */
  listAccounts(): Promise<Result<AccountInfo[], OrgsError>>;
  setAccountEnabled(login: string, enabled: boolean): Promise<Result<null, OrgsError>>;
  setOrgAccount(org: string, account: string): Promise<Result<null, OrgsError>>;
  listOrgs(): Promise<Result<Org[], OrgsError>>;
  /**
   * Starts fetching the viewer's orgs through gh in the background and
   * returns the stored orgs at once; new orgs are stored disabled and
   * orgs://refreshed announces the end.
   */
  refreshOrgs(): Promise<Result<Org[], OrgsError>>;
  /** Enables or disables syncing of one stored org. */
  setOrgEnabled(login: string, enabled: boolean): Promise<Result<null, OrgsError>>;
  /** A workspace's repos with their stored mute (never starts gh). */
  /** Every workspace, from the local database. */
  listWorkspaces(): Promise<Result<Workspace[], WorkspaceError>>;
  /** Creates a workspace; returns its id. */
  createWorkspace(name: string): Promise<Result<number, WorkspaceError>>;
  renameWorkspace(id: number, name: string): Promise<Result<null, WorkspaceError>>;
  deleteWorkspace(id: number): Promise<Result<null, WorkspaceError>>;
  /** Ignores or un-ignores a repo for sync discovery (S16). */
  setRepoIgnored(repoId: number, ignored: boolean): Promise<Result<null, RepoIgnoreError>>;
  listWorkspaceRepos(workspaceId: number): Promise<Result<WorkspaceRepo[], RepoMuteError>>;
  /** Stores a repo's mute flag (repo.is_muted); the inbox view then leaves its rows out. */
  setRepoMuted(repoId: number, muted: boolean): Promise<Result<null, RepoMuteError>>;
  /** One inbox bucket from the local database (never starts gh); repoId null = every repo. */
  inboxList(bucket: Bucket, repoId: number | null): Promise<Result<InboxRow_Serialize[], InboxError>>;
  /** Every bucket's count from the local database (never starts gh). */
  inboxCounts(): Promise<Result<InboxTally, InboxError>>;
  /** Plans a time-boxed review session of the given minutes over the Needs-me PRs (U46-U48); reads SQLite only. */
  planReviewSession(budgetMinutes: number, order: SessionOrder): Promise<Result<SessionPlan, InboxError>>;
  /** Saves how a finished session went into the local history (D10). */
  recordReviewSession(sessionId: string, results: SessionPrResult[]): Promise<Result<null, InboxError>>;
  /** The tray popover's data: the Needs-me count and the top five Needs-me rows (N9). */
  trayPopoverView(): Promise<Result<TrayPopoverView_Serialize, InboxError>>;
  /** One PR's summary and stored detail from the local database (never starts gh). */
  getPrDetail(prId: string): Promise<Result<PrDetailView_Serialize, DetailError>>;
  /** A PR's private local note; empty storage is null. */
  getPrNote(prId: string): Promise<Result<string | null, LocalReviewError>>;
  /** Stores or clears a PR's private local note. */
  setPrNote(prId: string, body: string): Promise<Result<null, LocalReviewError>>;
  /** A PR's private local checklist, in its stored order. */
  getPrChecklist(prId: string): Promise<Result<ChecklistEntry[], LocalReviewError>>;
  /** Replaces a PR's private local checklist. */
  setPrChecklist(prId: string, items: ChecklistEntry[]): Promise<Result<null, LocalReviewError>>;
  /** Marks a PR done locally and returns its previous state for undo. */
  markDone(prId: string): Promise<Result<UndoToken_Serialize, DispositionError>>;
  /** Snoozes a PR locally until the supplied UTC time and returns its previous state. */
  snooze(prId: string, until: string): Promise<Result<UndoToken_Serialize, DispositionError>>;
  unsnooze(prId: string): Promise<Result<UndoToken_Serialize, DispositionError>>;
  /** Pins a PR locally and returns its previous state for undo. */
  pin(prId: string): Promise<Result<UndoToken_Serialize, DispositionError>>;
  /** Removes a local pin and returns its previous state for undo. */
  unpin(prId: string): Promise<Result<UndoToken_Serialize, DispositionError>>;
  /** Restores the state carried by a previous disposition token. */
  undo(token: UndoToken_Serialize): Promise<Result<UndoToken_Serialize, DispositionError>>;
  /** Sets or replaces a PR's local follow-up reminder (UTC due time). */
  setPrReminder(prId: string, dueAt: string): Promise<Result<null, ReminderError>>;
  /** Clears a PR's local reminder. */
  clearPrReminder(prId: string): Promise<Result<null, ReminderError>>;
  /** A PR's reminder due time; none is null. */
  getPrReminder(prId: string): Promise<Result<string | null, ReminderError>>;
  /** Every stored reminder, soonest first. */
  listPrReminders(): Promise<Result<PrReminder[], ReminderError>>;
  /** Stored settings (D3 plus editor and terminal), from the local database. */
  getSettings(): Promise<Result<SettingsView, SettingsError>>;
  /** Validates and stores every setting; takes effect without restart. */
  setSettings(settings: SettingsView): Promise<Result<null, SettingsError>>;
  /** The native-notifications setting (off by default), N21. */
  getNotificationsEnabled(): Promise<Result<boolean, NotificationsError>>;
  /** Stores the native-notifications setting through set_notifications_enabled. */
  setNotificationsEnabled(enabled: boolean): Promise<Result<null, NotificationsError>>;
  /** Saved filters from `saved_filter`, from the local database. */
  listSavedFilters(): Promise<Result<SavedFilterRow[], SavedFilterError>>;
  /** Saves (or replaces) a named saved filter in `saved_filter`; returns its id. */
  saveSavedFilter(name: string, queryJson: string): Promise<Result<number, SavedFilterError>>;
  /** Deletes the saved filter with this id from `saved_filter`. */
  removeSavedFilter(id: number): Promise<Result<null, SavedFilterError>>;
  /** Opens (or reuses) PR `prId`'s worktree; progress arrives on onWorktreeProgress (W4, W9). */
  openWorktree(prId: string): Promise<Result<WorktreeInfo_Serialize, WorktreeCommandError>>;
  /** Fetches PR `prId` into its local clone when it moved, and lists its changed files (U58, U60). */
  openReview(prId: string): Promise<Result<ReviewData_Serialize, ReviewError>>;
  /** Both versions of one file by their git blobs, and where they differ (U58). */
  reviewFile(prId: string, oldBlob: string | null, newBlob: string | null, ignoreWhitespace: boolean): Promise<Result<FileDiff, ReviewError>>;
  /** One version of an image as a data URL (U61). */
  reviewImage(prId: string, path: string, blob: string): Promise<Result<ReviewImage, ReviewError>>;
  /** Marks a file viewed in version `blob`, or not viewed with null (U59). Local only. */
  setFileViewed(prId: string, path: string, blob: string | null): Promise<Result<null, ReviewError>>;
  /** Records the head just reviewed, or restores an earlier mark (U60). Local only. */
  setReviewed(prId: string, mark: ReviewMark | null): Promise<Result<null, ReviewError>>;
  /** The parts of a file GitHub takes comments on (U62). */
  commentHunks(prId: string, oldBlob: string | null, newBlob: string | null): Promise<Result<DiffChange[], ReviewError>>;
  /** Keeps a comment on this machine until the review is submitted (U62). */
  addReviewDraft(prId: string, draft: DraftInput_Serialize): Promise<Result<ReviewDraft_Serialize, ReviewError>>;
  /** Changes a waiting comment's text; `onFile` puts it on the whole file. */
  /** What assistants staged, when it is not `known` (U82). */
  stagedNews(prId: string, head: string, known: number[]): Promise<Result<StagedNews_Serialize, ReviewError>>;
  /** The MCP server's switch, and how to connect to it (U82). */
  assistantSetup(): Promise<Result<AssistantSetup, never>>;
  setAssistantEnabled(enabled: boolean): Promise<Result<null, AssistantError>>;
  updateReviewDraft(prId: string, id: number, body: string, onFile: boolean): Promise<Result<null, ReviewError>>;
  deleteReviewDraft(prId: string, id: number): Promise<Result<null, ReviewError>>;
  /** Keeps the unsent summary (U63). Local only. */
  setReviewSummary(prId: string, body: string): Promise<Result<null, ReviewError>>;
  /** Makes a waiting comment a private note, or a note a comment (U70). */
  setDraftPrivate(prId: string, id: number, on: boolean): Promise<Result<null, ReviewError>>;
  /** Answers a thread on GitHub at once (U68). */
  sendReply(prId: string, threadId: string, body: string): Promise<Result<null, SubmitError>>;
  /** Writes a general comment on the PR at once (U80). */
  sendComment(prId: string, body: string): Promise<Result<null, SubmitError>>;
  /** Asks someone who reviewed my PR to look again (U80). */
  askAgain(prId: string, login: string): Promise<Result<null, SubmitError>>;
  /** What people wrote was read up to `at`: the conversation, or one thread (U81). Local only. */
  markTalkSeen(prId: string, threadId: string | null, at: string): Promise<void>;
  /** Resolves a thread on GitHub, or reopens it (U68). */
  resolveThread(prId: string, threadId: string, resolved: boolean): Promise<Result<null, SubmitError>>;
  /** The blocks the PR only moved (U72). */
  movedCode(prId: string): Promise<Result<MovedBlock[], ReviewError>>;
  /** What failing checks say about the PR's lines (U73). */
  ciNotes(prId: string): Promise<Result<CiNotes | null, ReviewError>>;
  /** Finds text in the whole repo at the PR's head (U74). */
  findInRepo(prId: string, text: string, word: boolean): Promise<Result<FindResult, ReviewError>>;
  repoFile(prId: string, path: string): Promise<Result<RepoFile, ReviewError>>;
  /** The PR's threads with every comment in full (U75). */
  fullThreads(prId: string): Promise<Result<ThreadNotes_Serialize[], FixError>>;
  /** Puts a comment's suggested change into the PR's worktree. */
  applySuggestion(prId: string, commentId: string): Promise<Result<Applied, FixError>>;
  openInEditor(prId: string, path: string, line: number): Promise<Result<null, FixError>>;
  /** Ticks feedback off, on this machine only. */
  setThreadDone(prId: string, threadId: string, done: boolean): Promise<Result<null, ReviewError>>;
  /** The stack a PR is in, from the lowest up; empty when there is none (U76). */
  prStack(prId: string): Promise<Result<StackPr[], ReviewError>>;
  /** Submits comments and summary as one review on GitHub (R5). */
  submitReview(prId: string, head: string, verdict: ReviewVerdict, anyway: boolean): Promise<Result<null, SubmitError>>;
  /** Cancels the open in flight for `prId`; the partial directory is removed (W9). */
  cancelOpenWorktree(prId: string): Promise<Result<null, never>>;
  /** Launches the configured editor or terminal in the worktree at `path` (G3). */
  launchWorktree(path: string, target: ConfiguredCommand): Promise<Result<null, LaunchError>>;
  /** Maps a repo to its local clone (W10); the path must be a clone whose remote names the repo. */
  setRepoLocalPath(repoId: number, path: string): Promise<Result<null, ClonesError>>;
  /** Every repo of the enabled orgs with its clone state (the Repos view). */
  listRepos(): Promise<Result<RepoInfo_Serialize[], RepoCommandError>>;
  /** A repo's branch map as this machine knows it (U77). */
  repoMap(repoId: number): Promise<Result<RepoMap_Serialize, MapError>>;
  /** Fetches the branches first; changes no branch of the clone. */
  refreshRepoMap(repoId: number): Promise<Result<RepoMap_Serialize, MapError>>;
  /** Every stored org with where its repo list stands (never starts gh). */
  listRepoOrgs(): Promise<Result<RepoOrg[], OrgsError>>;
  /** Starts reading the repo lists that are due, or all of them with `force`; onRepoCatalog announces each org. */
  refreshRepoCatalog(force: boolean): Promise<Result<null, never>>;
  /** repos://catalog: an org's repo list started loading, was stored or failed. */
  onRepoCatalog(cb: (e: RepoCatalogChanged) => void): Promise<Unlisten>;
  /** Clones a repo to <root>/<org>/<repo>, over SSH unless `ssh` is false (HTTPS); progress arrives on onRepoClone. Returns the clone's path. */
  cloneRepo(repoId: number, ssh?: boolean): Promise<Result<string, RepoCommandError>>;
  /** Cancels the clone in flight for `repoId`; the partial folder is removed. */
  cancelCloneRepo(repoId: number): Promise<Result<null, never>>;
  /** repos://clone: one step of a clone_repo. */
  onRepoClone(cb: (p: RepoCloneProgress_Deserialize) => void): Promise<Unlisten>;
  /** worktree://progress: one step of an open_worktree. */
  onWorktreeProgress(cb: (p: WorktreeProgress_Deserialize) => void): Promise<Unlisten>;
  onSyncProgress(cb: (p: SyncProgress_Deserialize) => void): Promise<Unlisten>;
  onSyncDone(cb: (d: SyncDone_Deserialize) => void): Promise<Unlisten>;
}

const CHECK_GH_CODES: readonly CheckGhError[] = [
  "GhMissing",
  "NotAuthenticated",
  "RateLimited",
  "Network",
  "GraphQl",
  "Parse",
  "Forbidden",
];
const ORGS_CODES: readonly OrgsError[] = [
  "GhMissing",
  "NotAuthenticated",
  "RateLimited",
  "Network",
  "GraphQl",
  "Parse",
  "Forbidden",
  "InvalidLogin",
  "UnknownOrg",
  "AmbiguousOrg",
  "Database",
];
const WORKSPACE_CODES: readonly WorkspaceError[] = ["InvalidName", "UnknownWorkspace", "Database"];
const REPO_IGNORE_CODES: readonly RepoIgnoreError[] = ["UnknownRepo", "Database"];
const REPO_MUTE_CODES: readonly RepoMuteError[] = ["UnknownRepo", "Database"];
export const INBOX_CODES: readonly InboxError[] = ["MissingMe", "Database"];
export const DETAIL_CODES: readonly DetailError[] = ["NotFound", "Database"];
const SYNC_STATUS_CODES: readonly SyncStatusError[] = ["Database"];
const GH_STATUS_CODES: readonly GhStatusReadError[] = ["Database"];
const LOCAL_REVIEW_CODES: readonly LocalReviewError[] = ["BadPrId", "InvalidNote", "InvalidChecklist", "Database"];
const DISPOSITION_CODES: readonly DispositionError[] = ["BadPrId", "BadTime", "BadSnapshot", "Database"];
const CLONES_CODES: readonly ClonesError[] = ["UnknownRepo", "RemoteMismatch", "Database"];
const LAUNCH_CODES: readonly LaunchError[] = ["EmptyCommand", "InvalidCommand", "SpawnFailed", "Database"];
const WORKTREE_CODES: readonly WorktreeCommandError[] = [
  "UnknownPr",
  "NotCloned",
  "Layout",
  "PathTaken",
  "NotFound",
  "NotConfirmed",
  "Dirty",
  "NotLinked",
  "Cancelled",
  "Git",
  "Database",
];
const REVIEW_CODES: readonly ReviewError[] = ["UnknownPr", "NotCloned", "GitMissing", "Fetch", "NoBase", "Git", "Invalid", "Database"];
const MAP_CODES: readonly MapError[] = ["UnknownRepo", "NotCloned", "GitMissing", "Fetch", "Git", "Database"];
const FIX_CODES: readonly FixError[] = ["NoWorktree", "Offline", "NoSuggestion", "Changed", "NoFile", "Write", "Editor", "Local"];
const SUBMIT_CODES: readonly SubmitError[] = [
  "NotSent", "GhMissing", "NotAllowed", "WrongAccount", "Moved", "PendingThere", "OwnPr", "BadPlace", "Refused",
  "LeftPending", "Unsure", "Empty", "Unplaced", "Busy", "NotCleared", "Local",
];
const REPO_CODES: readonly RepoCommandError[] = [
  "UnknownRepo",
  "InvalidName",
  "InvalidRoot",
  "Exists",
  "Cancelled",
  "GitMissing",
  "CloneFailed",
  "CloneAuth",
  "CloneNotFound",
  "CloneNetwork",
  "CloneDisk",
  "Database",
];
const SETTINGS_CODES: readonly SettingsError[] = ["InvalidEditor", "InvalidTerminal", "Database"];
export type NotificationsError = "Database";
const NOTIFICATIONS_CODES: readonly NotificationsError[] = ["Database"];
const REMINDER_CODES: readonly ReminderError[] = ["BadPrId", "BadTime", "Database"];
export const SAVED_FILTER_CODES: readonly SavedFilterError[] = ["BadName", "BadQuery", "NotFound", "Database"];

export function toCode<E extends string>(err: unknown, known: readonly E[]): E | "Unknown" {
  return typeof err === "string" && (known as readonly string[]).includes(err) ? (err as E) : "Unknown";
}

async function call<T, E extends string>(f: () => Promise<T>, known: readonly E[]): Promise<Result<T, E>> {
  try {
    return { ok: await f() };
  } catch (e) {
    return { error: toCode(e, known) };
  }
}

export const tauriApi: Api = {
  checkGh: () => call(() => commands.checkGh(), CHECK_GH_CODES),
  syncStatus: () => call(() => commands.syncStatus(), SYNC_STATUS_CODES),
  getGhStatus: () => call(() => commands.getGhStatus(), GH_STATUS_CODES),
  refreshGhStatus: () => call(async () => (await commands.refreshGhStatus(), null), [] as never[]),
  refresh: () => call(() => commands.refresh(), [] as never[]),
  listAccounts: () => call(() => commands.listAccounts(), ORGS_CODES),
  setAccountEnabled: (login, enabled) => call(async () => (await commands.setAccountEnabled(login, enabled), null), ORGS_CODES),
  setOrgAccount: (org, account) => call(async () => (await commands.setOrgAccount(org, account), null), ORGS_CODES),
  listOrgs: () => call(() => commands.listOrgs(), ORGS_CODES),
  refreshOrgs: () => call(() => commands.refreshOrgs(), ORGS_CODES),
  setOrgEnabled: (login, enabled) => call(() => commands.setOrgEnabled(login, enabled), ORGS_CODES),
  listWorkspaces: () => call(() => commands.listWorkspaces(), WORKSPACE_CODES),
  createWorkspace: (name) => call(() => commands.createWorkspace(name), WORKSPACE_CODES),
  renameWorkspace: (id, name) => call(() => commands.renameWorkspace(id, name), WORKSPACE_CODES),
  deleteWorkspace: (id) => call(() => commands.deleteWorkspace(id), WORKSPACE_CODES),
  setRepoIgnored: (repoId, ignored) => call(async () => (await commands.setRepoIgnored(repoId, ignored), null), REPO_IGNORE_CODES),
  listWorkspaceRepos: (workspaceId) => call(() => commands.listWorkspaceRepos(workspaceId), REPO_MUTE_CODES),
  setRepoMuted: (repoId, muted) => call(async () => (await commands.setRepoMuted(repoId, muted), null), REPO_MUTE_CODES),
  inboxList: (bucket, repoId) => call(() => commands.inboxList(bucket, repoId), INBOX_CODES),
  inboxCounts: () => call(() => commands.inboxCounts(), INBOX_CODES),
  planReviewSession: (budgetMinutes, order) => call(() => commands.planReviewSession(budgetMinutes, order), INBOX_CODES),
  recordReviewSession: (sessionId, results) => call(() => commands.recordReviewSession(sessionId, results), INBOX_CODES),
  trayPopoverView: () => call(() => commands.trayPopoverView(), INBOX_CODES),
  getPrDetail: (prId) => call(() => commands.getPrDetail(prId), DETAIL_CODES),
  getPrNote: (prId) => call(() => commands.getPrNote(prId), LOCAL_REVIEW_CODES),
  setPrNote: (prId, body) => call(() => commands.setPrNote(prId, body), LOCAL_REVIEW_CODES),
  getPrChecklist: (prId) => call(() => commands.getPrChecklist(prId), LOCAL_REVIEW_CODES),
  setPrChecklist: (prId, items) => call(() => commands.setPrChecklist(prId, items), LOCAL_REVIEW_CODES),
  markDone: (prId) => call(() => commands.markDone(prId), DISPOSITION_CODES),
  snooze: (prId, until) => call(() => commands.snooze(prId, until), DISPOSITION_CODES),
  unsnooze: (prId) => call(() => commands.unsnooze(prId), DISPOSITION_CODES),
  pin: (prId) => call(() => commands.pin(prId), DISPOSITION_CODES),
  unpin: (prId) => call(() => commands.unpin(prId), DISPOSITION_CODES),
  undo: (token) => call(() => commands.undo(token), DISPOSITION_CODES),
  setPrReminder: (prId, dueAt) => call(async () => (await commands.setPrReminder(prId, dueAt), null), REMINDER_CODES),
  clearPrReminder: (prId) => call(async () => (await commands.clearPrReminder(prId), null), REMINDER_CODES),
  getPrReminder: (prId) => call(() => commands.getPrReminder(prId), REMINDER_CODES),
  listPrReminders: () => call(() => commands.listPrReminders(), REMINDER_CODES),
  getSettings: () => call(() => commands.getSettings(), SETTINGS_CODES),
  setSettings: (settings) => call(async () => (await commands.setSettings(settings), null), SETTINGS_CODES),
  getNotificationsEnabled: () => call(() => commands.getNotificationsEnabled(), NOTIFICATIONS_CODES),
  setNotificationsEnabled: (enabled) => call(async () => (await commands.setNotificationsEnabled(enabled), null), NOTIFICATIONS_CODES),
  listSavedFilters: () => call(() => commands.listSavedFilters(), SAVED_FILTER_CODES),
  saveSavedFilter: (name, queryJson) => call(() => commands.saveSavedFilter(name, queryJson), SAVED_FILTER_CODES),
  removeSavedFilter: (id) => call(async () => (await commands.removeSavedFilter(id), null), SAVED_FILTER_CODES),
  openWorktree: (prId) => call(() => commands.openWorktree(prId), WORKTREE_CODES),
  openReview: (prId) => call(() => commands.openReview(prId), REVIEW_CODES),
  reviewFile: (prId, oldBlob, newBlob, ws) => call(() => commands.reviewFile(prId, oldBlob, newBlob, ws), REVIEW_CODES),
  reviewImage: (prId, path, blob) => call(() => commands.reviewImage(prId, path, blob), REVIEW_CODES),
  setFileViewed: (prId, path, blob) => call(() => commands.setFileViewed(prId, path, blob), REVIEW_CODES),
  setReviewed: (prId, mark) => call(() => commands.setReviewed(prId, mark), REVIEW_CODES),
  commentHunks: (prId, oldBlob, newBlob) => call(() => commands.commentHunks(prId, oldBlob, newBlob), REVIEW_CODES),
  addReviewDraft: (prId, draft) => call(() => commands.addReviewDraft(prId, draft), REVIEW_CODES),
  stagedNews: (prId, head, known) => call(() => commands.stagedNews(prId, head, known), REVIEW_CODES),
  assistantSetup: () => call(() => commands.assistantSetup(), [] as never[]),
  setAssistantEnabled: (enabled) => call(async () => (await commands.setAssistantEnabled(enabled), null), ["Database"] as AssistantError[]),
  updateReviewDraft: (prId, id, body, onFile) => call(() => commands.updateReviewDraft(prId, id, body, onFile), REVIEW_CODES),
  deleteReviewDraft: (prId, id) => call(() => commands.deleteReviewDraft(prId, id), REVIEW_CODES),
  setReviewSummary: (prId, body) => call(() => commands.setReviewSummary(prId, body), REVIEW_CODES),
  setDraftPrivate: (prId, id, on) => call(() => commands.setDraftPrivate(prId, id, on), REVIEW_CODES),
  sendReply: (prId, threadId, body) => call(() => commands.sendReply(prId, threadId, body), SUBMIT_CODES),
  sendComment: (prId, body) => call(() => commands.sendComment(prId, body), SUBMIT_CODES),
  askAgain: (prId, login) => call(() => commands.askAgain(prId, login), SUBMIT_CODES),
  // Not saved: it is shown as new once more.
  markTalkSeen: async (prId, threadId, at) => void (await commands.markTalkSeen(prId, threadId, at).catch(() => {})),
  resolveThread: (prId, threadId, resolved) => call(() => commands.resolveThread(prId, threadId, resolved), SUBMIT_CODES),
  movedCode: (prId) => call(() => commands.movedCode(prId), REVIEW_CODES),
  ciNotes: (prId) => call(() => commands.ciNotes(prId), REVIEW_CODES),
  findInRepo: (prId, text, word) => call(() => commands.findInRepo(prId, text, word), REVIEW_CODES),
  repoFile: (prId, path) => call(() => commands.repoFile(prId, path), REVIEW_CODES),
  fullThreads: (prId) => call(() => commands.fullThreads(prId), FIX_CODES),
  applySuggestion: (prId, commentId) => call(() => commands.applySuggestion(prId, commentId), FIX_CODES),
  openInEditor: (prId, path, line) => call(() => commands.openInEditor(prId, path, line), FIX_CODES),
  setThreadDone: (prId, threadId, done) => call(() => commands.setThreadDone(prId, threadId, done), REVIEW_CODES),
  prStack: (prId) => call(() => commands.prStack(prId), REVIEW_CODES),
  submitReview: (prId, head, verdict, anyway) => call(() => commands.submitReview(prId, head, verdict, anyway), SUBMIT_CODES),
  cancelOpenWorktree: (prId) => call(async () => (await commands.cancelOpenWorktree(prId), null), []),
  setRepoLocalPath: (repoId, path) => call(() => commands.setRepoLocalPath(repoId, path), CLONES_CODES),
  launchWorktree: (path, target) => call(() => commands.launchWorktree(path, target), LAUNCH_CODES),
  listRepos: () => call(() => commands.listRepos(), REPO_CODES),
  repoMap: (repoId) => call(() => commands.repoMap(repoId), MAP_CODES),
  refreshRepoMap: (repoId) => call(() => commands.refreshRepoMap(repoId), MAP_CODES),
  listRepoOrgs: () => call(() => commands.listRepoOrgs(), ORGS_CODES),
  refreshRepoCatalog: (force) => call(async () => (await commands.refreshRepoCatalog(force), null), []),
  onRepoCatalog: (cb) => events.reposCatalog.listen((e) => cb(e.payload)),
  cloneRepo: (repoId, ssh = true) => call(() => commands.cloneRepo(repoId, ssh), REPO_CODES),
  cancelCloneRepo: (repoId) => call(async () => (await commands.cancelCloneRepo(repoId), null), []),
  onRepoClone: (cb) => events.reposClone.listen((e) => cb(e.payload)),
  onWorktreeProgress: (cb) => events.worktreeProgress.listen((e) => cb(e.payload)),
  onSyncProgress: (cb) => events.syncProgress.listen((e) => cb(e.payload)),
  onSyncDone: (cb) => events.syncDone.listen((e) => cb(e.payload)),
  onGhStatus: (cb) => events.ghStatus.listen((e) => cb(e.payload.status)),
  onOrgsRefreshed: (cb) => events.orgsRefreshed.listen((e) => cb(e.payload)),
};
