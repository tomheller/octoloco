// Thin wrapper over the generated Tauri bindings. Components take an `Api`
// so tests can pass a mock; nothing here decides anything. Failed commands
// come back as typed codes only ("Unknown" for anything else), never as raw
// backend text.
import {
  commands,
  events,
  type Bucket,
  type CheckGhError,
  type DetailError,
  type InboxError,
  type InboxRow_Serialize,
  type InboxTally,
  type GhStatus_Serialize,
  type Org,
  type PrDetailView_Serialize,
  type OrgsError,
  type ScopeSyncStatus_Serialize,
  type SyncDone_Deserialize,
  type SyncProgress_Deserialize,
  type SyncStatusError,
  type TriggerOutcome,
} from "./bindings";

export type Result<T, E> = { ok: T } | { error: E | "Unknown" };
export type Unlisten = () => void;

export interface Api {
  checkGh(): Promise<Result<GhStatus_Serialize, CheckGhError>>;
  syncStatus(): Promise<Result<ScopeSyncStatus_Serialize[], SyncStatusError>>;
  /** Starts one sync now; refusals are outcomes, not errors. */
  refresh(): Promise<Result<TriggerOutcome, never>>;
  /** Stored orgs, from the local database only. */
  listOrgs(): Promise<Result<Org[], OrgsError>>;
  /** Fetches the viewer's orgs through gh; new orgs are stored disabled. */
  refreshOrgs(): Promise<Result<Org[], OrgsError>>;
  /** Enables or disables syncing of one stored org. */
  setOrgEnabled(login: string, enabled: boolean): Promise<Result<null, OrgsError>>;
  /** One inbox bucket from the local database (never starts gh); repoId null = every repo. */
  inboxList(bucket: Bucket, repoId: number | null): Promise<Result<InboxRow_Serialize[], InboxError>>;
  /** Every bucket's count from the local database (never starts gh). */
  inboxCounts(): Promise<Result<InboxTally, InboxError>>;
  /** One PR's summary and stored detail from the local database (never starts gh). */
  getPrDetail(prId: string): Promise<Result<PrDetailView_Serialize, DetailError>>;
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
export const INBOX_CODES: readonly InboxError[] = ["MissingMe", "Database"];
export const DETAIL_CODES: readonly DetailError[] = ["NotFound", "Database"];
const SYNC_STATUS_CODES: readonly SyncStatusError[] = ["Database"];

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
  refresh: () => call(() => commands.refresh(), [] as never[]),
  listOrgs: () => call(() => commands.listOrgs(), ORGS_CODES),
  refreshOrgs: () => call(() => commands.refreshOrgs(), ORGS_CODES),
  setOrgEnabled: (login, enabled) => call(() => commands.setOrgEnabled(login, enabled), ORGS_CODES),
  inboxList: (bucket, repoId) => call(() => commands.inboxList(bucket, repoId), INBOX_CODES),
  inboxCounts: () => call(() => commands.inboxCounts(), INBOX_CODES),
  getPrDetail: (prId) => call(() => commands.getPrDetail(prId), DETAIL_CODES),
  onSyncProgress: (cb) => events.syncProgress.listen((e) => cb(e.payload)),
  onSyncDone: (cb) => events.syncDone.listen((e) => cb(e.payload)),
};
