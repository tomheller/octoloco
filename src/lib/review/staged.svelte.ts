// U82: comments an assistant staged over MCP, which the user has yet to check.
import type { ReviewDraft_Serialize } from "../bindings";

/** Goes up when the review view changed what is staged, for the detail pane. */
export const stagedChanges = $state({ n: 0 });

export const isStaged = (d: ReviewDraft_Serialize) => !!d.staged_by;

/** What the view shows after news: mine as they are, the staged ones as they
 * are now. One being edited stays, whatever happened to it. */
export function withStaged(have: readonly ReviewDraft_Serialize[], now: readonly ReviewDraft_Serialize[], editing: number | null) {
  const kept = have.filter((d) => !isStaged(d) || d.id === editing);
  return [...kept, ...now.filter((d) => !kept.some((k) => k.id === d.id))];
}
