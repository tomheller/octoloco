// Why a fix step did not happen (U75).
import type { FixError } from "../bindings";

const WHY: Record<FixError | "Unknown", string> = {
  NoWorktree: "This pull request has no worktree yet.",
  Offline: "GitHub could not be reached. Nothing was changed.",
  NoSuggestion: "This comment no longer has one suggestion for lines of the new version.",
  Changed: "These lines are not in your worktree as the suggestion knew them. It may be applied already, or you changed them.",
  NoFile: "This file is not in your worktree.",
  Write: "The file could not be written.",
  Editor: "The editor could not be started. Set its command in Settings.",
  Local: "That did not work. Sync and try again.",
  Unknown: "That did not work.",
};
export const fixWhy = (e: FixError | "Unknown") => WHY[e] ?? WHY.Unknown;
