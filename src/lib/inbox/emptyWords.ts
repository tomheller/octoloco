// What an empty PR list says (U53): what the list is for, why nothing is in it
// and what fills it. The inbox-zero words stay in viewModel.ts.
import type { InboxBucketView } from "../shell/view";

/** Why the app has no PRs at all: no org is on, or nothing was synced yet. */
export type SetupGap = "no-orgs" | "not-synced";
/** The button an empty list offers. */
export type EmptyAction = "choose-orgs" | "sync" | "clear-filters";

export interface EmptyWords {
  icon: string;
  title: string;
  body: string;
  action: { id: EmptyAction; label: string } | null;
}

const BUCKETS: Record<InboxBucketView, { icon: string; title: string; body: string }> = {
  Pinned: {
    icon: "pin",
    title: "Nothing pinned",
    body: "Pin a PR to keep it at hand whatever happens on it: select it and press p. It stays here until you unpin it.",
  },
  Waiting: {
    icon: "pend",
    title: "Nothing is waiting on others",
    body: "PRs where the next step is someone else's show up here, such as yours that wait for a review or for CI. They move to the inbox when it is your turn.",
  },
  Snoozed: {
    icon: "snooze",
    title: "Nothing snoozed",
    body: "Snooze a PR to set it aside until later: select it and press s. It comes back on time, or sooner if someone acts on it.",
  },
  Done: {
    icon: "check",
    title: "Nothing done yet",
    body: "Mark a PR as done with e and it moves here. It comes back to the inbox when something new happens on it.",
  },
};

/** The words for an empty list, or null when plain inbox zero says it best. */
export function emptyWords(o: { bucket: InboxBucketView | null; filtering: boolean; setup: SetupGap | null }): EmptyWords | null {
  if (o.setup === "no-orgs") {
    return {
      icon: "inbox",
      title: "No org is turned on",
      body: "Octoloco collects the open PRs that involve you from the orgs you turn on, and sorts them by what needs you next. Choose at least one to start; your own account counts too.",
      action: { id: "choose-orgs", label: "Choose orgs" },
    };
  }
  if (o.setup === "not-synced") {
    return {
      icon: "sync",
      title: "Waiting for the first sync",
      body: "Your orgs are turned on, but no sync has finished yet. PRs that involve you appear here as soon as one has.",
      action: { id: "sync", label: "Sync now" },
    };
  }
  if (o.filtering) {
    return {
      icon: "search",
      title: "No PR matches",
      body: `The search or org filter above hides every PR ${o.bucket ? `in ${o.bucket}` : "that needs you"}.`,
      action: { id: "clear-filters", label: "Clear filters" },
    };
  }
  return o.bucket ? { ...BUCKETS[o.bucket], action: null } : null;
}
