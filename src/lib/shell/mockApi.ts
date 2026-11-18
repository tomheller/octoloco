// Test double for the Api wrapper: no Tauri, events fired by hand.
import type { Api } from "../api";
import type { GhStatus_Serialize, ScopeSyncStatus_Serialize, SyncDone_Deserialize, SyncProgress_Deserialize } from "../bindings";

type GhR = Awaited<ReturnType<Api["checkGh"]>>;
type SsR = Awaited<ReturnType<Api["syncStatus"]>>;
type RfR = Awaited<ReturnType<Api["refresh"]>>;

export const GH_OK: GhStatus_Serialize = {
  installed: true,
  authenticated: true,
  user: "tomh",
  scopes: ["repo", "read:org"],
  has_read_org: true,
  rate_limits: [
    { resource: "core", remaining: 4999, limit: 5000, reset: 4_102_444_800 },
    { resource: "graphql", remaining: 4812, limit: 5000, reset: 4_102_444_800 },
  ],
};

export interface MockApi extends Api {
  gh: GhR;
  status: SsR;
  /** What refresh() resolves to; replace with a function to control timing. */
  refreshImpl: () => Promise<RfR>;
  emitProgress(p: SyncProgress_Deserialize): void;
  emitDone(d: SyncDone_Deserialize): void;
  calls: { checkGh: number; syncStatus: number; refresh: number };
}

export function mockApi(gh: GhR = { ok: GH_OK }, rows: ScopeSyncStatus_Serialize[] = []): MockApi {
  const progressCbs: Array<(p: SyncProgress_Deserialize) => void> = [];
  const doneCbs: Array<(d: SyncDone_Deserialize) => void> = [];
  const m: MockApi = {
    gh,
    status: { ok: rows },
    calls: { checkGh: 0, syncStatus: 0, refresh: 0 },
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
