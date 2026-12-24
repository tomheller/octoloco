// The feedback on my own PR, as a list to work through (U75). Pure.
import type { ReviewThread_Serialize } from "../bindings";
import { linesOf } from "./anchor";

/** Nothing left to do about it. */
export const settled = (t: ReviewThread_Serialize) => t.done || t.resolved;

/** By file as listed, then by line; files the PR no longer changes last. */
export function feedbackOrder(threads: readonly ReviewThread_Serialize[], paths: readonly string[]): ReviewThread_Serialize[] {
  const place = (t: ReviewThread_Serialize) => {
    const i = paths.indexOf(t.path);
    return i < 0 ? paths.length : i;
  };
  const line = (t: ReviewThread_Serialize) => linesOf(t.anchor)?.end.line ?? 0;
  return [...threads].sort((a, b) => place(a) - place(b) || a.path.localeCompare(b.path) || line(a) - line(b));
}
