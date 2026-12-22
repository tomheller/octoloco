// U13/U28/U29: the worktree commands the shell and the PR detail pane use.
// App provides them through context so the inbox components need no new props.
import { commands, type WorktreeInfo_Serialize, type WorktreeScan } from "../bindings";

export const WORKTREES_KEY = Symbol("worktrees");

export type WorktreesApi = {
  list(): Promise<WorktreeInfo_Serialize[]>;
  /** Looks on disk for clones and their worktrees, then `list` has them (W16). */
  scan?(): Promise<WorktreeScan>;
  /** Removes recorded worktree `id` with confirmation; rejects with a code string (W2). */
  remove(id: number): Promise<void>;
};

export const tauriWorktrees: WorktreesApi = {
  list: () => commands.listWorktrees(),
  scan: () => commands.scanWorktrees(),
  remove: async (id) => {
    await commands.removeWorktree(id, true);
  },
};

/** The message shown when remove_worktree refuses or fails. */
export function removeMessage(path: string, err: unknown): string {
  if (err === "Dirty") return `${path} has uncommitted changes and was not removed.`;
  if (err === "NotFound") return `${path} is no longer recorded.`;
  if (err === "NotLinked") return `${path} is not a linked worktree and was not removed.`;
  return `${path} could not be removed.`;
}

/** What a manual scan tells the user. */
export function describeWorktreeScan(s: WorktreeScan): string {
  const n = (k: number, one: string) => `${k} ${one}${k === 1 ? "" : "s"}`;
  if (s.clones === 0) return "None of your repos is cloned yet, so there was nowhere to look.";
  const parts = [`Looked in ${n(s.clones, "cloned repo")}: ${n(s.found, "worktree")} found, ${s.added} new.`];
  if (s.removed > 0) parts.push(`${s.removed} no longer on disk.`);
  if (s.unreadable > 0) parts.push(`${n(s.unreadable, "clone")} could not be read.`);
  return parts.join(" ");
}
