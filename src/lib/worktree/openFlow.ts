// W8, W9: the pure parts of the open-in-worktree flow. planFor mirrors the
// Rust render_layout and pr_branch so the confirmation can show the target
// path and fetch before open_worktree runs; stepFor maps one worktree://progress
// event onto a Progress step.
import type { WorktreeProgress_Deserialize } from "../bindings";

export type LaunchChoice = "editor" | "terminal";

export type OpenPlan = {
  path: string;
  fetch: { remote: string; refspec: string };
  launch: LaunchChoice;
};

export type ProgressStep =
  | { kind: "started"; path: string }
  | { kind: "line"; text: string }
  | { kind: "done"; path: string };

/** The plan for opening PR `number` of `repoFullName` ("org/name"); null when the layout is unusable. */
export function planFor(
  repoFullName: string,
  number: number,
  settings: { worktree_root: string; worktree_layout: string },
): OpenPlan | null {
  const [org, repo] = repoFullName.split("/");
  if (!org || !repo) return null;
  const root = settings.worktree_root.replace(/\/+$/, "");
  const path = settings.worktree_layout
    .replaceAll("{root}", root)
    .replaceAll("{org}", org)
    .replaceAll("{repo}", repo)
    .replaceAll("{number}", String(number));
  // The backend refuses a layout that leaves the root or has an unknown placeholder.
  if (!settings.worktree_layout.includes("{root}") || path.includes("{") || path.split("/").some((s) => s === "..")) return null;
  return {
    path,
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
