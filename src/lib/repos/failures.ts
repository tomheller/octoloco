// Why clones failed, kept for the life of the app (not just the Repos view),
// so a failure is still there after you leave and come back, and the wizard
// and the Repos view agree. Pure helpers over a small store.
import { writable } from "svelte/store";
import type { RepoCommandError } from "../bindings";

export type CloneFailure = RepoCommandError | "Unknown";

/** repo_id -> last progress line of a running clone; outlives the Repos view. */
export const cloneRunning = writable<Record<number, string>>({});

/** repo_id -> why its last clone failed. Cleared when it is cloned. */
export const cloneFailures = writable<Record<number, CloneFailure>>({});

export function recordFailure(repoId: number, code: CloneFailure) {
  cloneFailures.update((m) => ({ ...m, [repoId]: code }));
}
export function clearFailure(repoId: number) {
  cloneFailures.update((m) => {
    const { [repoId]: _gone, ...rest } = m;
    return rest;
  });
}

export const MESSAGES: Record<CloneFailure, string> = {
  UnknownRepo: "This repo is no longer known. Sync and try again.",
  InvalidName: "The repo name cannot be used as a folder.",
  InvalidRoot: "The code root in Settings is not a usable folder.",
  Exists: "Something is already at the clone folder.",
  Cancelled: "Cancelled.",
  CloneRunning: "It is being cloned already.",
  GitMissing: "git is not installed.",
  CloneFailed: "git could not clone it. Try the command below in a terminal.",
  CloneAuth: "Couldn't sign in to GitHub. For SSH, add your key to GitHub (check with ssh -T git@github.com); for HTTPS, run gh auth setup-git.",
  CloneNotFound: "The repo was not found or this account cannot see it. An org may need SAML single sign-on authorised for your token.",
  CloneNetwork: "GitHub could not be reached. Check the connection and retry.",
  CloneDisk: "The disk is full.",
  Database: "The clone could not be recorded.",
  Unknown: "The clone failed.",
};

/** Errors worth showing; a cancel is not a failure. */
export const isFailure = (c: CloneFailure) => c !== "Cancelled" && c !== "CloneRunning";
/** Failures where every other repo will fail the same way, so Clone all stops. */
export const stopsBatch = (c: CloneFailure) => c === "CloneAuth" || c === "CloneDisk" || c === "GitMissing" || c === "InvalidRoot";
/** Clones go over SSH first; HTTPS is worth offering after these. */
export const httpsMightHelp = (c: CloneFailure) => c === "CloneAuth" || c === "CloneNotFound" || c === "CloneFailed";

/** The fix for a batch-stopping failure, in words. */
export function batchAdvice(c: CloneFailure): string {
  return c === "CloneAuth" ? "Clone all stopped: couldn't sign in to GitHub. Add your SSH key to GitHub, or retry over HTTPS (needs gh auth setup-git)."
    : c === "CloneDisk" ? "Clone all stopped: the disk is full."
    : c === "GitMissing" ? "Clone all stopped: git is not installed."
    : "Clone all stopped: the code root in Settings is not usable.";
}
