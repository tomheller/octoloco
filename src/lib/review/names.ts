// The name under the pointer (U74).
type CaretDoc = Document & { caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null };

/** The run of letters, digits, `_` and `$` around `at`; null when there is none. */
export function wordAround(text: string, at: number): string | null {
  const is = (c: string | undefined) => !!c && /[\p{L}\p{N}_$]/u.test(c);
  let [a, b] = [at, at];
  while (is(text[a - 1])) a--;
  while (is(text[b])) b++;
  return b - a > 1 ? text.slice(a, b) : null;
}

export function nameAt(x: number, y: number): string | null {
  const doc = document as CaretDoc;
  const pos = doc.caretPositionFromPoint?.(x, y);
  // WebKit (Linux and macOS windows) knows only the older name.
  const range = pos ? null : (document.caretRangeFromPoint?.(x, y) ?? null);
  const node = pos?.offsetNode ?? range?.startContainer;
  const line = (node instanceof Element ? node : node?.parentElement)?.closest?.(".line");
  if (!node || !line) return null;
  // Colouring may split a name over several nodes: look at the whole line.
  let before = 0;
  const walk = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
  while (walk.nextNode() && walk.currentNode !== node) before += walk.currentNode.textContent?.length ?? 0;
  return wordAround(line.textContent ?? "", before + (pos?.offset ?? range?.startOffset ?? 0));
}
