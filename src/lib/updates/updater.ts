// The in-app updater's state machine and schedule. It decides when to look for
// a newer release and what the UI says; the backend does the looking, the
// downloading and the signature check. Nothing here downloads on its own: a
// found update waits for the user to choose Install, and a restart waits for
// them to choose Restart.

import { writable, type Readable } from "svelte/store";

export interface UpdateInfo {
  version: string;
  current: string;
  notes: string | null;
}

export type UpdateErrorCode = "Unavailable" | "BadSignature" | "Install" | "NothingPending" | "Database" | "Unknown";

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "available"; info: UpdateInfo }
  | { kind: "installing"; info: UpdateInfo }
  | { kind: "ready"; info: UpdateInfo }
  | { kind: "failed"; info: UpdateInfo; code: UpdateErrorCode };

/** What the controller needs from the backend; tests pass a double. */
export interface UpdaterApi {
  check(): Promise<{ ok: UpdateInfo | null } | { err: UpdateErrorCode }>;
  install(): Promise<{ ok: null } | { err: UpdateErrorCode }>;
  restart(): Promise<void>;
  getChecks(): Promise<boolean>;
  setChecks(enabled: boolean): Promise<{ ok: null } | { err: UpdateErrorCode }>;
  version(): Promise<string>;
}

export interface UpdaterOptions {
  /** True while a sync, clone or worktree job runs; automatic checks wait. */
  isBusy?: () => boolean;
  now?: () => number;
  /** First automatic check after start. */
  startDelayMs?: number;
  /** Between automatic checks. */
  everyMs?: number;
  /** Re-ask when a check was held back because the app was busy. */
  busyRetryMs?: number;
}

export const DAY_MS = 24 * 3600 * 1000;

export interface Updater {
  state: Readable<UpdateState>;
  /** Epoch ms of the last finished check (manual or automatic), or null. */
  lastChecked: Readable<number | null>;
  /** Outcome of the last manual check, for the Settings card. */
  manualResult: Readable<"none" | "current" | "found" | "failed">;
  /** Versions the user dismissed this session; the banner stays hidden for them. */
  dismissed: Readable<string | null>;
  start(): void;
  stop(): void;
  checkNow(): Promise<void>;
  install(): Promise<void>;
  restart(): Promise<void>;
  dismiss(): void;
  api: UpdaterApi;
}

export function createUpdater(api: UpdaterApi, opts: UpdaterOptions = {}): Updater {
  const isBusy = opts.isBusy ?? (() => false);
  const now = opts.now ?? Date.now;
  const startDelay = opts.startDelayMs ?? 30_000;
  const every = opts.everyMs ?? DAY_MS;
  const busyRetry = opts.busyRetryMs ?? 60_000;

  const state = writable<UpdateState>({ kind: "idle" });
  const lastChecked = writable<number | null>(null);
  const manualResult = writable<"none" | "current" | "found" | "failed">("none");
  const dismissed = writable<string | null>(null);
  let current: UpdateState = { kind: "idle" };
  state.subscribe((s) => (current = s));
  let timer: ReturnType<typeof setTimeout> | null = null;
  let running = false;

  function schedule(ms: number) {
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => void tick(), ms);
  }

  async function tick() {
    timer = null;
    if (!running) return;
    // A found update is already waiting for the user; look again tomorrow.
    if (current.kind !== "idle") return schedule(every);
    if (!(await api.getChecks().catch(() => true))) return schedule(every);
    if (isBusy()) return schedule(busyRetry);
    await runCheck(false);
    if (running) schedule(every);
  }

  async function runCheck(manual: boolean) {
    if (current.kind === "checking" || current.kind === "installing") return;
    const before = current;
    state.set({ kind: "checking" });
    const r = await api.check().catch((): { err: UpdateErrorCode } => ({ err: "Unknown" }));
    lastChecked.set(now());
    if ("err" in r) {
      state.set(before.kind === "available" || before.kind === "ready" ? before : { kind: "idle" });
      if (manual) manualResult.set("failed");
      return;
    }
    if (r.ok) {
      state.set({ kind: "available", info: r.ok });
      if (manual) manualResult.set("found");
    } else {
      state.set({ kind: "idle" });
      if (manual) manualResult.set("current");
    }
  }

  return {
    state,
    lastChecked,
    manualResult,
    dismissed,
    api,
    start() {
      if (running) return;
      running = true;
      schedule(startDelay);
    },
    stop() {
      running = false;
      if (timer !== null) clearTimeout(timer);
      timer = null;
    },
    async checkNow() {
      manualResult.set("none");
      await runCheck(true);
    },
    async install() {
      if (current.kind !== "available" && current.kind !== "failed") return;
      const info = current.info;
      state.set({ kind: "installing", info });
      const r = await api.install().catch((): { err: UpdateErrorCode } => ({ err: "Unknown" }));
      state.set("err" in r ? { kind: "failed", info, code: r.err } : { kind: "ready", info });
    },
    async restart() {
      if (current.kind === "ready") await api.restart();
    },
    dismiss() {
      if (current.kind === "available" || current.kind === "failed") dismissed.set(current.info.version);
    },
  };
}

/** The release page for a version, where its notes and installers live. */
export function releaseUrl(version: string): string {
  return `https://github.com/tomheller/octoloco/releases/tag/v${version}`;
}
