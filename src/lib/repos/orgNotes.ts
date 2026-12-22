// Words for the orgs in the Repos view: why a list could not be read, and
// which orgs or accounts are missing from it.
import type { SyncErrorCode } from "../bindings";

const REASONS: Record<SyncErrorCode, string> = {
  GhMissing: "The GitHub CLI isn't installed.",
  NotAuthenticated: "gh isn't signed in as the account that owns this org.",
  RateLimited: "GitHub's rate limit is used up; it is tried again later.",
  Network: "GitHub could not be reached.",
  GraphQl: "GitHub refused it. If the org uses single sign-on, authorize gh for it.",
  Parse: "GitHub's reply could not be read.",
  Forbidden: "GitHub refused it. If the org uses single sign-on, authorize gh for it.",
  MissingNodeId: "GitHub's reply was incomplete.",
  Database: "The local database could not be written.",
};

export function catalogReason(code: SyncErrorCode | null | undefined): string {
  return code ? REASONS[code] : "";
}

const MAX_NAMES = 6;

/** "a, b and 3 more". */
export function namesOf(names: readonly string[]): string {
  if (names.length <= MAX_NAMES) return names.join(", ");
  return `${names.slice(0, MAX_NAMES).join(", ")} and ${names.length - MAX_NAMES} more`;
}
