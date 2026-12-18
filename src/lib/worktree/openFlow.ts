// W8, W9: the pure parts of the open-in-worktree flow. planFor mirrors the
// Rust worktree_path and pr_branch so the confirmation can show the target
// path and fetch before open_worktree runs; stepFor maps one worktree://progress
// event onto a Progress step.
import type { WorktreeProgress_Deserialize } from "../bindings";

/** Where a new worktree is launched: the editor, a terminal, or a Claude Code desktop session. */
export type LaunchChoice = "editor" | "terminal" | "claude";

export type OpenPlan = {
  path: string;
  fetch: { remote: string; refspec: string };
  launch: LaunchChoice;
};

export type ProgressStep =
  | { kind: "started"; path: string }
  | { kind: "line"; text: string }
  | { kind: "done"; path: string };

/** The clone folder: where the repo is cloned, else where the Clone button would put it (`<root>/<org>/<repo>`). */
export function clonePath(repoFullName: string, root: string, localPath: string | null = null): string | null {
  if (localPath) return localPath.replace(/\/+$/, "");
  const [org, repo] = repoFullName.split("/");
  if (!org || !repo || org.includes("..") || repo.includes("..")) return null;
  return `${root.replace(/\/+$/, "")}/${org}/${repo}`;
}

/** The plan for opening PR `number` of `repoFullName` ("org/name"): `<clone>.worktrees/pr-<n>` next to the clone. */
export function planFor(
  repoFullName: string,
  number: number,
  settings: { worktree_root: string },
  localPath: string | null = null,
): OpenPlan | null {
  const clone = clonePath(repoFullName, settings.worktree_root, localPath);
  if (!clone) return null;
  return {
    path: `${clone}.worktrees/pr-${number}`,
    fetch: { remote: "origin", refspec: `+refs/pull/${number}/head:refs/heads/octoloco/pr-${number}` },
    launch: "editor",
  };
}

/** One progress event as a Progress step; null for an event that carries nothing to show. */
export function stepFor(e: WorktreeProgress_Deserialize): ProgressStep | null {
  switch (e.step) {
    case "Fetching":
      return { kind: "line", text: "Fetching from origin" };
    case "Started":
      return e.path ? { kind: "started", path: e.path } : null;
    case "Line":
      return e.line ? { kind: "line", text: e.line } : null;
    case "Done":
      return e.path ? { kind: "done", path: e.path } : null;
  }
}
