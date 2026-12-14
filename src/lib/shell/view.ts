// Which screen or inbox bucket the main slot shows.
import type { Bucket } from "../bindings";

export type InboxBucketView = Exclude<Bucket, "NeedsMe">;
export type View = "inbox" | "status" | "orgs" | "workspaces" | "settings" | "worktrees" | "repos" | InboxBucketView;
