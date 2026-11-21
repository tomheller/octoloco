// R4: the gh status the UI shows comes from the stored check (get_gh_status
// and gh://status), never from waiting on gh. This turns a stored check into
// the result shape the status functions already read: a failed check is its
// typed code only; text that is not a known code is "Unknown".
import type { GhStatus_Serialize, StoredGhStatus } from "../bindings";
import type { GhResultIn } from "./pill";

/** The stored check as a gh result, or null when nothing is stored yet. */
export function storedGhResult(s: StoredGhStatus | null | undefined): GhResultIn | null {
  if (!s || typeof s !== "object") return null;
  const err = s.error;
  if (err != null) {
    const code = typeof err === "object" && typeof err.Code === "string" ? err.Code : "Unknown";
    return { error: code };
  }
  const ok: GhStatus_Serialize = {
    installed: s.installed,
    authenticated: s.authenticated,
    user: s.user ?? null,
    scopes: s.scopes,
    has_read_org: s.has_read_org,
    rate_limits: s.rate_limits,
  };
  return { ok };
}
