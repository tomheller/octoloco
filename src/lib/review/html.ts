// Works on the markup highlight.js makes: escaped text and <span> tags only.

export const escapeHtml = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#x27;");

/** Splits highlighted text into lines, closing and reopening the spans that cross a line end. */
export function splitLines(html: string): string[] {
  const out: string[] = [];
  let open: string[] = [];
  for (const line of html.split("\n")) {
    const before = open.join("");
    for (const tag of line.match(/<span[^>]*>|<\/span>/g) ?? []) open = tag === "</span>" ? open.slice(0, -1) : [...open, tag];
    out.push(before + line.replace(/\r$/, "") + "</span>".repeat(open.length));
  }
  return out;
}

/** Wraps characters [from, to) of a highlighted line in <mark>, around its spans. */
export function markRange(html: string, from: number, to: number): string {
  if (to <= from) return html;
  let out = "";
  let at = 0;
  let on = false;
  // A tag, an entity (one character of text) or a character.
  for (const [tok] of html.matchAll(/<[^>]*>|&[^;\s]+;|[^]/g)) {
    if (tok.length > 1 && tok[0] === "<") {
      if (on) out += "</mark>";
      on = false;
      out += tok;
      continue;
    }
    const want = at >= from && at < to;
    if (want !== on) out += want ? "<mark>" : "</mark>";
    on = want;
    out += tok;
    at++;
  }
  return on ? out + "</mark>" : out;
}
