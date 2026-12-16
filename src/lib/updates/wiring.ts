// The real backend behind the updater controller: the typed update commands,
// with failures reduced to codes (never raw backend text).
import { commands } from "../bindings";
import type { UpdateErrorCode, UpdaterApi } from "./updater";

const KNOWN: readonly UpdateErrorCode[] = ["Unavailable", "BadSignature", "Install", "NothingPending", "Database"];

export function toUpdateCode(e: unknown): UpdateErrorCode {
  return typeof e === "string" && (KNOWN as readonly string[]).includes(e) ? (e as UpdateErrorCode) : "Unknown";
}

export const tauriUpdater: UpdaterApi = {
  check: () => commands.checkForUpdate().then((ok) => ({ ok }), (e) => ({ err: toUpdateCode(e) })),
  install: () => commands.installUpdate().then(() => ({ ok: null }), (e) => ({ err: toUpdateCode(e) })),
  restart: async () => {
    await commands.restartApp();
  },
  getChecks: () => commands.getUpdateChecks(),
  setChecks: (enabled) => commands.setUpdateChecks(enabled).then(() => ({ ok: null }), (e) => ({ err: toUpdateCode(e) })),
  version: () => commands.appVersion(),
};
