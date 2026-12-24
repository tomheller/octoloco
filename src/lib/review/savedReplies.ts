// Comments the user writes often (U69), kept on this machine.
const KEY = "octoloco.review.replies";
const MAX = 50;

export function loadReplies(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string" && x.trim() !== "") : [];
  } catch {
    return [];
  }
}

/** Keeps the list; false when there is no room or no storage. */
export function storeReplies(list: readonly string[]): boolean {
  try {
    localStorage.setItem(KEY, JSON.stringify(list));
    return true;
  } catch {
    return false;
  }
}

/** The list with `text` first, without a second copy of it. */
export const withReply = (list: readonly string[], text: string): string[] =>
  [text.trim(), ...list.filter((r) => r !== text.trim())].slice(0, MAX);

/** Those with every word of `q` in them. */
export function findReplies(list: readonly string[], q: string): string[] {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  return list.filter((r) => words.every((w) => r.toLowerCase().includes(w)));
}
