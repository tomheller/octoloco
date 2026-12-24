// Suggested changes (U66), written the way GitHub reads them: a fenced block
// named "suggestion" whose lines replace the commented ones. Pure.
import type { Anchor } from "../bindings";
import { linesOf } from "./anchor";
import { lines } from "./diff";

export type Part =
  | { text: string }
  /** `whole` is false when the text was cut before the block ended. */
  | { suggestion: string[]; whole: boolean };

const FENCE = /^ {0,3}(`{3,}|~{3,})\s*(.*?)\s*$/;

/** A comment as plain text and suggested changes, in order. */
export function partsOf(body: string): Part[] {
  const parts: Part[] = [];
  let text: string[] = [];
  let fence: string | null = null;
  let code: string[] | null = null;
  const flush = () => {
    const t = text.join("\n").trim();
    if (t) parts.push({ text: t });
    text = [];
  };
  for (const l of body.replace(/\r\n/g, "\n").split("\n")) {
    const m = FENCE.exec(l);
    if (fence !== null) {
      const ends = !!m && m[2] === "" && m[1][0] === fence[0] && m[1].length >= fence.length;
      if (ends) fence = null;
      if (!code) text.push(l);
      else if (ends) {
        parts.push({ suggestion: code, whole: true });
        code = null;
      } else code.push(l);
    } else if (m && !(m[1][0] === "`" && m[2].includes("`"))) {
      fence = m[1];
      if (m[2].toLowerCase() === "suggestion") {
        flush();
        code = [];
      } else text.push(l);
    } else text.push(l);
  }
  if (code) parts.push({ suggestion: code, whole: false });
  flush();
  return parts;
}

export const hasSuggestion = (body: string) => partsOf(body).some((p) => "suggestion" in p);

/** A block with these lines, ready to be changed. */
export function suggestionOf(code: readonly string[]): string {
  // Longer than any fence in the lines themselves.
  const longest = Math.max(2, ...code.map((l) => /`{3,}/.exec(l)?.[0].length ?? 0));
  const fence = "`".repeat(longest + 1);
  return [`${fence}suggestion`, ...code, fence].join("\n");
}

/**
 * The lines a comment is about, as they are in the new version; null when
 * GitHub could not apply a suggestion there.
 */
export function targetOf(a: Anchor, text: string | null): string[] | null {
  const l = linesOf(a);
  if (!l || text === null || l.start.old || l.end.old) return null;
  const all = lines(text);
  return l.end.line <= all.length ? all.slice(l.start.line - 1, l.end.line) : null;
}

export const sameLines = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((l, i) => l === b[i]);

/** A comment in a few words, for lists. */
export function gist(body: string): string {
  return partsOf(body).map((p) => ("text" in p ? p.text : "Suggested change")).join(" · ");
}
