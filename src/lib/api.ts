// Thin wrapper over the generated Tauri bindings. Components take an `Api`
// so tests can pass a mock; nothing here decides anything. Failed commands
// come back as typed codes only ("Unknown" for anything else), never as raw
// backend text.
import {
  commands,
  events,
  type CheckGhError,
  type GhStatus_Serialize,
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
  onSyncProgress: (cb) => events.syncProgress.listen((e) => cb(e.payload)),
  onSyncDone: (cb) => events.syncDone.listen((e) => cb(e.payload)),
};
