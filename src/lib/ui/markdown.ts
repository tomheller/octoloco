// The Markdown people write on GitHub (U78), as plain data that a component
// draws: no HTML is ever produced from it. What is not known here stays text.
// Every search is bounded, so no text can make it slow.
import { isWebUrl } from "../opener";

export type Inline =
  | { t: "text"; s: string }
  | { t: "code"; s: string }
  | { t: "b" | "i" | "s"; c: Inline[] }
  | { t: "a"; url: string; c: Inline[] };

export type Block =
  | { t: "p"; c: Inline[] }
  | { t: "h"; c: Inline[] }
  | { t: "code"; s: string }
  | { t: "quote"; c: Block[] }
  | { t: "list"; ordered: boolean; start: number; items: { done: boolean | null; c: Block[] }[] }
  | { t: "table"; rows: Inline[][][] }
  | { t: "hr" };

const DEEPEST = 8;
/** Emphasis longer than this is not looked for. */
const FAR = 2000;

const LINK = /!?\[((?:[^[\]\n]|\[[^[\]\n]{0,300}\](?:\([^()\n]{0,2000}\))?){0,500})\]\(<?([^\s()<>]{1,2000}(?:\([^\s()]{0,200}\)[^\s()<>]{0,500})?)>?(?:\s{1,5}"[^"\n]{0,300}")?\)/y;
const URL_TEXT = /https?:\/\/[^\s<>"'`]{1,2000}/y;
const TAG = /<\/?([a-z][a-z0-9]{0,15})(\s[^<>]{0,2000})?\s?\/?>/iy;
const TAGS = new Set("a b br center code dd details div dl dt em font h1 h2 h3 h4 h5 h6 hr i img ins kbd li ol p picture pre q s samp source span strong strike sub summary sup table tbody td tfoot th thead tr u ul var video".split(" "));
const word = (c: string | undefined) => !!c && /[\p{L}\p{N}_]/u.test(c);
const space = (c: string | undefined) => c === undefined || /\s/.test(c);

function at(re: RegExp, s: string, i: number): RegExpExecArray | null {
  re.lastIndex = i;
  return re.exec(s);
}

/** Text on lines of its own keeps its line breaks, as on GitHub. */
export function inlineOf(s: string, depth = 0, inLink = false): Inline[] {
  const out: Inline[] = [];
  let text = "";
  const push = (n: Inline) => {
    if (text) out.push({ t: "text", s: text });
    text = "";
    out.push(n);
  };
  const link = (url: string, c: Inline[]) => {
    if (inLink || !isWebUrl(url)) {
      if (text) out.push({ t: "text", s: text });
      text = "";
      out.push(...c);
    } else push({ t: "a", url, c });
  };
  for (let i = 0; i < s.length; ) {
    const ch = s[i];
    if (ch === "\\" && /[!-/:-@[-`{-~]/.test(s[i + 1] ?? "")) {
      text += s[i + 1];
      i += 2;
      continue;
    }
    if (ch === "`") {
      let n = 1;
      while (s[i + n] === "`") n++;
      const run = "`".repeat(n);
      const end = s.indexOf(run, i + n);
      if (end > 0 && s[end + n] !== "`") {
        push({ t: "code", s: s.slice(i + n, end).replace(/\n/g, " ").trim() });
        i = end + n;
      } else {
        text += run;
        i += n;
      }
      continue;
    }
    if (ch === "[" || (ch === "!" && s[i + 1] === "[")) {
      const m = at(LINK, s, i);
      if (m && depth < DEEPEST) {
        link(m[2], ch === "!" ? [{ t: "text", s: m[1] || "Image" }] : inlineOf(m[1], depth + 1, true));
        i += m[0].length;
        continue;
      }
    } else if (ch === "<") {
      const auto = s[i + 1] === "h" ? at(URL_TEXT, s, i + 1) : null;
      if (auto && s[i + 1 + auto[0].length] === ">") {
        link(auto[0], [{ t: "text", s: auto[0] }]);
        i += auto[0].length + 2;
        continue;
      }
      const m = at(TAG, s, i);
      const tag = m?.[1].toLowerCase();
      if (m && tag && TAGS.has(tag)) {
        if (tag === "br") text += "\n";
        else if (tag === "img") {
          const src = /\ssrc\s?=\s?["']([^"']+)["']/i.exec(m[2] ?? "")?.[1];
          const alt = /\salt\s?=\s?["']([^"']+)["']/i.exec(m[2] ?? "")?.[1];
          if (src) link(src, [{ t: "text", s: alt ?? "Image" }]);
        }
        i += m[0].length;
        continue;
      }
    } else if (ch === "h" && !word(s[i - 1])) {
      const m = at(URL_TEXT, s, i);
      if (m) {
        let url = m[0];
        while (/[.,;:!?*_~)\]]/.test(url[url.length - 1]) && !(url.endsWith(")") && url.includes("("))) url = url.slice(0, -1);
        link(url, [{ t: "text", s: url }]);
        i += url.length;
        continue;
      }
    } else if (ch === "*" || ch === "_" || ch === "~") {
      const two = s[i + 1] === ch;
      const n = two ? 2 : 1;
      const mark = ch.repeat(n);
      const starts = !space(s[i + n]) && !(ch === "_" && word(s[i - 1])) && (two || ch !== "~") && depth < DEEPEST;
      let end = -1;
      if (starts) {
        const near = s.slice(i + n, i + n + FAR);
        for (let j = near.indexOf(mark, 1); j > 0; j = near.indexOf(mark, j + 1)) {
          const k = i + n + j;
          // One star does not end at two; three end the inner first.
          if (n === 1 && s[k + 1] === ch) {
            j++;
            continue;
          }
          if (n === 2 && s[k + 2] === ch) continue;
          if (space(s[k - 1]) || (ch === "_" && word(s[k + n]))) continue;
          end = k;
          break;
        }
      }
      if (end > 0) {
        push({ t: ch === "~" ? "s" : two ? "b" : "i", c: inlineOf(s.slice(i + n, end), depth + 1, inLink) });
        i = end + n;
      } else {
        text += mark;
        i += n;
      }
      continue;
    }
    text += ch;
    i++;
  }
  if (text) out.push({ t: "text", s: text });
  return out;
}

const FENCE = /^ {0,3}(`{3,}|~{3,})([^`]*)$/;
const ITEM = /^( *)([-*+]|\d{1,9}[.)])(?: +(.*)|)$/;
const HR = /^([-*_])(?: *\1){2,}$/;
const HEAD = /^#{1,6}\s+(.*)$/;
const RULER = /^\|?\s?:?-+[-:| ]*$/;
const indent = (l: string) => l.length - l.trimStart().length;

/** Starts something else than more of the same paragraph. */
const breaks = (l: string) => FENCE.test(l) || HEAD.test(l.trim()) || HR.test(l.trim()) || ITEM.test(l) || l.trimStart().startsWith(">");

const cells = (l: string) =>
  l.trim().replace(/^\|/, "").replace(/\|$/, "").split(/(?<!\\)\|/).map((c) => inlineOf(c.trim()));

function blocks(ls: string[], depth: number): Block[] {
  const out: Block[] = [];
  const para = (text: string) => {
    const c = inlineOf(text.trim());
    if (c.some((n) => n.t !== "text" || n.s.trim())) out.push({ t: "p", c });
  };
  if (depth > DEEPEST) {
    para(ls.join("\n"));
    return out;
  }
  for (let i = 0; i < ls.length; ) {
    const l = ls[i];
    const bare = l.trim();
    if (!bare) {
      i++;
      continue;
    }
    const fence = FENCE.exec(l);
    if (fence) {
      const code: string[] = [];
      for (i++; i < ls.length; i++) {
        const end = ls[i].trim();
        if (end.length >= fence[1].length && end.startsWith(fence[1]) && !end.replaceAll(fence[1][0], "")) break;
        code.push(ls[i]);
      }
      i++;
      out.push({ t: "code", s: code.join("\n") });
      continue;
    }
    const head = HEAD.exec(bare);
    if (head) {
      out.push({ t: "h", c: inlineOf(head[1]) });
      i++;
      continue;
    }
    if (HR.test(bare)) {
      out.push({ t: "hr" });
      i++;
      continue;
    }
    if (bare.startsWith(">")) {
      const inner: string[] = [];
      for (; i < ls.length && ls[i].trimStart().startsWith(">"); i++) inner.push(ls[i].trimStart().replace(/^> ?/, ""));
      out.push({ t: "quote", c: blocks(inner, depth + 1) });
      continue;
    }
    const first = ITEM.exec(l);
    if (first) {
      const ordered = /\d/.test(first[2]);
      const base = first[1].length;
      const items: string[][] = [];
      for (; i < ls.length; i++) {
        const it = ITEM.exec(ls[i]);
        const deep = indent(ls[i]);
        if (it && deep <= base + 1 && !HR.test(ls[i].trim())) {
          if (deep < base || /\d/.test(it[2]) !== ordered) break;
          items.push([it[3] ?? ""]);
        } else if (!ls[i].trim() || deep > base) items[items.length - 1].push(ls[i].slice(Math.min(deep, base + first[2].length + 1)));
        else if (ls[i - 1].trim() && !breaks(ls[i])) items[items.length - 1].push(ls[i]);
        else break;
      }
      out.push({
        t: "list",
        ordered,
        start: ordered ? parseInt(first[2], 10) : 1,
        items: items.map((body) => {
          const task = /^\[([ xX])\](?: +|$)/.exec(body[0]);
          if (task) body[0] = body[0].slice(task[0].length);
          return { done: task ? task[1] !== " " : null, c: blocks(body, depth + 1) };
        }),
      });
      continue;
    }
    if (l.includes("|") && ls[i + 1]?.includes("|") && RULER.test(ls[i + 1].trim())) {
      const rows = [cells(l)];
      for (i += 2; i < ls.length && ls[i].includes("|"); i++) rows.push(cells(ls[i]));
      out.push({ t: "table", rows });
      continue;
    }
    const text = [l];
    for (i++; i < ls.length && ls[i].trim() && !breaks(ls[i]); i++) text.push(ls[i]);
    para(text.map((x) => x.trim()).join("\n"));
  }
  return out;
}

/** Without HTML comments, which templates are full of; those in code stay. */
function visible(ls: string[]): string[] {
  const out: string[] = [];
  let fence: string | null = null;
  let hidden = false;
  for (const l of ls) {
    const m = hidden ? null : FENCE.exec(l);
    if (fence ? m && m[1].startsWith(fence) && !m[2].trim() : m) fence = fence ? null : m![1];
    if (fence || m) {
      out.push(l);
      continue;
    }
    let left = "";
    let cut = hidden;
    for (let i = 0; i < l.length; ) {
      const j = l.indexOf(hidden ? "-->" : "<!--", i);
      if (!hidden) left += j < 0 ? l.slice(i) : l.slice(i, j);
      if (j < 0) break;
      cut = true;
      i = j + (hidden ? 3 : 4);
      hidden = !hidden;
    }
    // A line that was only a comment leaves no gap.
    if (!cut || left.trim()) out.push(left);
  }
  return out;
}

export function markdownOf(text: string): Block[] {
  return blocks(visible(text.replace(/\r\n?/g, "\n").replace(/\t/g, "    ").split("\n")), 0);
}

/** Nothing to show: empty, or only a template's hidden hints. */
export const isBlank = (text: string | null) => text === null || markdownOf(text).length === 0;
