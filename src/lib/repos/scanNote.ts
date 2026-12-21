// What a manual "Rescan folders" tells the user, so a miss can be traced from the screen alone.
import type { ScanSummary } from "../bindings";

const list = (xs: string[]) => xs.join(", ");

/** One paragraph: where it looked, what it found, and the reasons a clone could have been missed. */
export function describeScan(s: Partial<ScanSummary> | undefined, root: string, total: number): string {
  if (!s || typeof s.matched !== "number") return `Looked in ${root} and your clone folders.`;
  const parts = [`Looked in ${root} and your clone folders: ${s.git_folders ?? "?"} git folder${s.git_folders === 1 ? "" : "s"} found, ${s.matched} of ${total} repos matched.`];
  if (s.unreadable) parts.push(`${s.unreadable} could not be read${s.first_error ? ` (git said: ${s.first_error})` : ""}.`);
  if (s.not_listed?.length) parts.push(`On disk but not in this list: ${list(s.not_listed)}. Is their org enabled?`);
  if (s.skipped_dirs?.length) parts.push(`Folders not entered (not the name of an enabled org): ${list(s.skipped_dirs)}.`);
  if (s.other_remotes?.length) parts.push(`Remotes that are not GitHub: ${list(s.other_remotes)}.`);
  return parts.join(" ");
}
