// U78: Markdown as data. Unknown things stay text, and no text is slow.
import { describe, expect, it } from "vitest";
import { inlineOf, isBlank, markdownOf, type Block, type Inline } from "./markdown";

/** A short form: b(…), i(…), s(…), `code`, a(url|…). */
const flat = (l: Inline[]): string => l.map((n) => (n.t === "text" ? n.s : n.t === "code" ? `\`${n.s}\`` : n.t === "a" ? `a(${n.url}|${flat(n.c)})` : `${n.t}(${flat(n.c)})`)).join("");
const say = (b: Block): unknown =>
  b.t === "p" ? flat(b.c) : b.t === "h" ? `# ${flat(b.c)}` : b.t === "code" ? { code: b.s } : b.t === "hr" ? "---" : b.t === "quote" ? { quote: b.c.map(say) } : b.t === "table" ? { rows: b.rows.map((r) => r.map(flat)) } : { [b.ordered ? `from ${b.start}` : "list"]: b.items.map((i) => [...(i.done === null ? [] : [i.done]), ...i.c.map(say)]) };
const read = (s: string) => markdownOf(s).map(say);

describe("inline", () => {
  it.each([
    ["**bold** and *it* and _it_ and ~~gone~~", "b(bold) and i(it) and i(it) and s(gone)"],
    ["***both***", "b(i(both))"],
    ["snake_case_name and 2 * 3 * 4 and ** no **", "snake_case_name and 2 * 3 * 4 and ** no **"],
    ["`a **b** _c_` and ``x ` y``", "`a **b** _c_` and `x ` y`"],
    ["open ` tick and \\*star\\*", "open ` tick and *star*"],
    ["[a `b`](https://x.dev/a_(b)?q=1 \"t\")", "a(https://x.dev/a_(b)?q=1|a `b`)"],
    ["see https://x.dev/a_b_c, (https://x.dev/d).", "see a(https://x.dev/a_b_c|https://x.dev/a_b_c), (a(https://x.dev/d|https://x.dev/d))."],
    ["<https://x.dev>", "a(https://x.dev|https://x.dev)"],
    ["![shot](https://x.dev/s.png)", "a(https://x.dev/s.png|shot)"],
    ["[![ci](https://x.dev/b.svg)](https://x.dev/ci)", "a(https://x.dev/ci|ci)"],
    ['<img width="10" alt="A view" src="https://x.dev/v.png" />', "a(https://x.dev/v.png|A view)"],
    ["[bad](javascript:alert(1)) [rel](docs/a.md)", "bad rel"],
    ["a<br>b <kbd>x</kbd> <T> 1 < 2", "a\nb x <T> 1 < 2"],
    ["<script>x</script>", "<script>x</script>"],
  ])("%s", (s, want) => expect(flat(inlineOf(s))).toBe(want));
});

describe("blocks", () => {
  it("reads headings, text, lists in lists, tasks and rules", () => {
    expect(read("# A\ntext\nmore\n\n- one\n  - in\n  more\n- two\n\n3. x\n4. y\n\n* [x] did\n* [ ] to do\n\n---\nend")).toEqual([
      "# A", "text\nmore", { list: [["one", { list: [["in\nmore"]] }], ["two"]] }, { "from 3": [["x"], ["y"]] }, { list: [[true, "did"], [false, "to do"]] }, "---", "end",
    ]);
  });
  it("reads code, quotes and tables", () => {
    expect(read("```ts\n<!-- a -->\n# no\n```\n> q\n> - l\n\n| a | b |\n|:--|--:|\n| `x` | 1 \\| 2 |\n\nafter")).toEqual([
      { code: "<!-- a -->\n# no" }, { quote: ["q", { list: [["l"]] }] }, { rows: [["a", "b"], ["`x`", "1 | 2"]] }, "after",
    ]);
    expect(read("~~~\nopen to the end")).toEqual([{ code: "open to the end" }]);
  });
  it("leaves out a template's hidden hints", () => {
    expect(read("a <!-- x --> b\n<!-- more\nlines -->\nc")).toEqual(["a  b\nc"]);
    expect(isBlank("<!-- Describe\nit -->\n<details></details>\n")).toBe(true);
    expect(isBlank(null)).toBe(true);
    expect(isBlank("x")).toBe(false);
  });
  it.each(["*", "`", "[", "![", "<", "> ", "- ", "_a", "**a ", "[a](", "<a ", "|", "https://", "<!--", "~~~\n", "[[a](", "``` ", "- \n", "# ", "* a*"])("is quick on %j many times", (s) => {
    const t0 = performance.now();
    markdownOf(s.repeat(65_536 / s.length));
    expect(performance.now() - t0).toBeLessThan(1500);
  });
});
