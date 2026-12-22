// Which screen or inbox bucket the main slot shows.
import type { Bucket } from "../bindings";

export type InboxBucketView = Exclude<Bucket, "NeedsMe">;
/** True on the screens that list PRs, where the search and org filters apply. */
export const isPrList = (v: View) => v === "inbox" || v === "Pinned" || v === "Waiting" || v === "Done" || v === "Snoozed";
export type View = "inbox" | "status" | "orgs" | "workspaces" | "settings" | "worktrees" | "repos" | InboxBucketView;
