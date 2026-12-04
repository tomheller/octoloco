// U13/U28/U29: the worktree commands the shell and the PR detail pane use.
// App provides them through context so the inbox components need no new props.
import { commands, type WorktreeInfo_Serialize } from "../bindings";

export const WORKTREES_KEY = Symbol("worktrees");

export type WorktreesApi = {
  list(): Promise<WorktreeInfo_Serialize[]>;
  /** Removes recorded worktree `id` with confirmation; rejects with a code string (W2). */
  remove(id: number): Promise<void>;
};

export const tauriWorktrees: WorktreesApi = {
  list: () => commands.listWorktrees(),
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
