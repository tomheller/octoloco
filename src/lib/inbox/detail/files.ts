// Files changed (U9 part 9): pure helpers over get_pr_detail's files,
// files_total and files_truncated. No diff in v1: path and line counts only.
import type { PrFile } from "../../bindings";

export interface FilesView {
  files: readonly PrFile[];
  /** Lines added and deleted across the stored files. */
  additions: number;
  deletions: number;
  /** Files GitHub reports that are not stored; null when the list is whole. */
  hidden: number | null;
  /** True when the list is a prefix (stored flag, or the total says more). */
  truncated: boolean;
}

const count = (n: unknown) => (typeof n === "number" && Number.isFinite(n) && n > 0 ? Math.floor(n) : 0);

export function filesView(
  files: readonly PrFile[] | null | undefined,
  total: number | null | undefined,
  truncatedFlag: boolean | null | undefined,
): FilesView {
  const list = Array.isArray(files) ? files : [];
  const additions = list.reduce((s, f) => s + count(f.additions), 0);
  const deletions = list.reduce((s, f) => s + count(f.deletions), 0);
  const known = typeof total === "number" && Number.isFinite(total) ? Math.max(0, total - list.length) : null;
  const truncated = truncatedFlag === true || (known !== null && known > 0);
  return { files: list, additions, deletions, hidden: truncated ? known : null, truncated };
}

/** The note under a truncated list. */
export function hiddenNote(v: FilesView): string | null {
  if (!v.truncated) return null;
  if (v.hidden === null || v.hidden === 0) return "More files changed than are shown.";
  return `${v.hidden.toLocaleString("en-US")} more file${v.hidden === 1 ? "" : "s"} not shown.`;
}

const STATUS_WORD: Record<string, string> = {
  added: "added",
  removed: "removed",
  renamed: "renamed",
  copied: "copied",
};

/** A compact status word for unusual files; modified and changed show none. */
export function statusWord(status: string | null | undefined): string | null {
  return STATUS_WORD[(status ?? "").trim().toLowerCase()] ?? null;
}
