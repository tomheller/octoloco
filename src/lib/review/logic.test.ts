// U58, U61: rows, folding, word marks, highlighting, tree and pixel maths.
import { describe, expect, it } from "vitest";
import { buildRows, lines, wordDiff, type Row } from "./diff";
import { escapeHtml, markRange, splitLines } from "./html";
import { highlightLines, languageOf } from "./highlight";
import { pixelDiff, share } from "./pixels";
import { loadPrefs, savePrefs } from "./prefs";
import { treeOrder, treeRows } from "./tree";

const C = (old_start: number, old_count: number, new_start: number, new_count: number) => ({ old_start, old_count, new_start, new_count });
const none = new Set<number>();
const show = (rows: Row[]) =>
  rows.map((r) => (r.t === "gap" ? `~${r.count}` : r.t === "same" ? `${r.old}=${r.new}` : `${r.old ?? ""}>${r.new ?? ""}${r.first ? "*" : ""}`));

describe("rows", () => {
  it("folds what is far from a change and numbers both sides", () => {
    const rows = buildRows([C(10, 1, 10, 2), C(13, 1, 14, 0)], 30, "unified", none);
    expect(show(rows)).toEqual(["~7", "7=7", "8=8", "9=9", "10>*", ">10", ">11", "11=12", "12=13", "13>*", "14=14", "15=15", "16=16", "~13"]);
  });
  it("pairs old and new side by side", () => {
    expect(show(buildRows([C(1, 1, 1, 2)], 3, "split", none))).toEqual(["0=0", "1>1*", ">2", "2=3"]);
  });
  it("opens one folded part, or all; never folds a single line", () => {
    const c = [C(10, 1, 10, 1)];
    expect(buildRows(c, 30, "unified", new Set([0])).filter((r) => r.t === "gap")).toEqual([{ t: "gap", id: 1, count: 16 }]);
    expect(buildRows(c, 30, "unified", "all").some((r) => r.t === "gap")).toBe(false);
    expect(buildRows([C(4, 1, 4, 1)], 5, "unified", none).some((r) => r.t === "gap")).toBe(false);
  });
  it("shows an added and an unchanged file", () => {
    expect(show(buildRows([C(0, 0, 0, 2)], 0, "unified", none))).toEqual([">0*", ">1"]);
    expect(show(buildRows([], 5, "unified", none))).toEqual(["~5"]);
  });
  it("counts lines as git does", () => {
    expect(lines("")).toEqual([]);
    expect(lines("a\r\n\nb")).toEqual(["a", "", "b"]);
    expect(lines("a\n")).toEqual(["a"]);
  });
});

describe("word marks", () => {
  it("finds the part that differs", () => {
    expect(wordDiff("let total = 1;", "let total = 25;")).toEqual({ old: [12, 13], new: [12, 14] });
    expect(wordDiff("aa", "aaa")).toEqual({ old: [2, 2], new: [2, 3] });
  });
  it("says nothing about unrelated lines", () => {
    expect(wordDiff("import x from 'y'", "}")).toBeNull();
  });
  it("never cuts an emoji in half", () => {
    // 😀 and 😁 share their first code unit; 😀 and 🨀 their second.
    expect(wordDiff("say 😀 now", "say 😁 now")).toEqual({ old: [4, 6], new: [4, 6] });
    expect(wordDiff("say 😀 now", "say \u{1FA00} now")).toEqual({ old: [4, 6], new: [4, 6] });
    expect(wordDiff("ok 😀", "ok 😀😀")).toEqual({ old: [5, 5], new: [5, 7] });
  });
  it("marks across spans and entities", () => {
    expect(markRange('a&lt;<span class="k">bc</span>d', 1, 3)).toBe('a<mark>&lt;</mark><span class="k"><mark>b</mark>c</span>d');
    expect(markRange("abc", 1, 1)).toBe("abc");
  });
});

describe("highlighting", () => {
  it("knows files by ending and by name", () => {
    expect(languageOf("src/App.svelte")).toBe("xml");
    expect(languageOf("a/Dockerfile")).toBe("dockerfile");
    expect(languageOf("x/main.rs")).toBe("rs");
    expect(languageOf("notes.unknown")).toBeNull();
  });
  it("keeps spans whole on every line", () => {
    expect(splitLines('<span class="c">a\nb</span>c')).toEqual(['<span class="c">a</span>', '<span class="c">b</span>c']);
    const out = highlightLines("/* one\n two */\nlet a = 1;\n", "a.ts");
    expect(out).toHaveLength(4);
    expect(out[1]).toMatch(/^<span class="hljs-comment">.*<\/span>$/);
  });
  it("never lets file content become markup", () => {
    const evil = `<img src=x onerror="alert(1)">`;
    for (const path of ["a.html", "a.unknown", "a.md", "a.svelte"]) {
      const el = document.createElement("div");
      el.innerHTML = markRange(highlightLines(evil, path)[0], 3, 9);
      expect(el.querySelector("img")).toBeNull();
      expect(el.textContent).toBe(evil);
    }
    expect(escapeHtml("<a & 'b'>")).toBe("&lt;a &amp; &#x27;b&#x27;&gt;");
  });
});

describe("tree", () => {
  const files = ["z.txt", "src/lib/b.ts", "src/lib/a10.ts", "src/lib/a2.ts", "docs/x/y/z.md"].map((path) => ({ path }));
  it("puts folders first and joins single ones", () => {
    expect(treeRows(files).map((r) => `${" ".repeat(r.depth)}${r.name}`)).toEqual(["docs/x/y", " z.md", "src/lib", " a2.ts", " a10.ts", " b.ts", "z.txt"]);
  });
  it("closes a folder but keeps the order for the keys", () => {
    expect(treeRows(files, new Set(["src/lib"])).map((r) => r.name)).toEqual(["docs/x/y", "z.md", "src/lib", "z.txt"]);
    expect(treeOrder(files).map((f) => f.path)[1]).toBe("src/lib/a2.ts");
  });
});

describe("pixels", () => {
  const px = (...p: number[][]) => new Uint8ClampedArray(p.flat());
  it("counts and marks what differs", () => {
    const d = pixelDiff(px([0, 0, 0, 255], [10, 10, 10, 255]), px([0, 0, 0, 255], [20, 10, 10, 255]), 0);
    expect(d.changed).toBe(1);
    expect([...d.out.slice(4)]).toEqual([255, 0, 128, 255]);
  });
  it("lets small differences through, and invisible ones always", () => {
    expect(pixelDiff(px([10, 0, 0, 255]), px([20, 0, 0, 255]), 0.1).changed).toBe(0);
    expect(pixelDiff(px([200, 0, 0, 0]), px([0, 9, 0, 0]), 0).changed).toBe(0);
    expect(pixelDiff(px([0, 0, 0, 0]), px([0, 0, 0, 255]), 0).changed).toBe(1);
  });
  it("never calls a real difference 0%", () => {
    expect([share(0, 9), share(1, 1e6), share(1, 200), share(1, 4)]).toEqual(["0%", "under 0.01%", "0.50%", "25.0%"]);
  });
});

describe("prefs", () => {
  it("keeps the choice and ignores what it does not know", () => {
    savePrefs({ mode: "split", hideWhitespace: true, image: "swipe", order: "reading" });
    expect(loadPrefs()).toEqual({ mode: "split", hideWhitespace: true, image: "swipe", order: "reading" });
    localStorage.setItem("octoloco.review.view", '{"mode":"x","image":3}');
    expect(loadPrefs()).toEqual({ mode: "unified", hideWhitespace: false, image: "side", order: "folders" });
    localStorage.setItem("octoloco.review.view", "null");
    expect(loadPrefs().mode).toBe("unified");
  });
});
