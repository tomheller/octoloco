// U66: suggested changes as GitHub writes them.
import { describe, expect, it } from "vitest";
import { gist, partsOf, suggestionOf, targetOf } from "./suggest";

describe("suggestions", () => {
  it.each<[string, string, unknown]>([
    ["only words", "a\n\nb", [{ text: "a\n\nb" }]],
    ["words around a block", "Why?\n\n```suggestion\n  a\n\n  b\n```\nOr not.", [{ text: "Why?" }, { suggestion: ["  a", "", "  b"], whole: true }, { text: "Or not." }]],
    ["Windows line ends", "```suggestion\r\na\r\n```", [{ suggestion: ["a"], whole: true }]],
    ["nothing left: the lines go", "```suggestion\n```", [{ suggestion: [], whole: true }]],
    ["one empty line", "```suggestion\n\n```", [{ suggestion: [""], whole: true }]],
    ["a fence inside", "````suggestion\n```js\nx\n```\n````", [{ suggestion: ["```js", "x", "```"], whole: true }]],
    ["inside another block it is an example", "~~~\n```suggestion\na\n```\n~~~", [{ text: "~~~\n```suggestion\na\n```\n~~~" }]],
    ["other code is words", "```js\na\n```", [{ text: "```js\na\n```" }]],
    ["in a sentence it is words", "```suggestion``` is how", [{ text: "```suggestion``` is how" }]],
    ["cut short", "```suggestion\na\nb", [{ suggestion: ["a", "b"], whole: false }]],
  ])("reads %s", (_, body, parts) => expect(partsOf(body)).toEqual(parts));

  it.each([[["a"]], [[]], [[""]], [["```", "x", "`````js"]], [["\ta ``` b"]]])("reads back what it writes: %j", (code) => {
    expect(partsOf(suggestionOf(code))).toEqual([{ suggestion: code, whole: true }]);
  });

  it("is only for lines of the new version", () => {
    const L = (a: number, b: number, oldA = false, oldB = oldA) => ({ Lines: { start: { old: oldA, line: a }, end: { old: oldB, line: b } } });
    const text = "a\r\nb\r\nc\r\n";
    expect(targetOf(L(2, 3), text)).toEqual(["b", "c"]);
    for (const a of [L(2, 3, true), L(2, 3, true, false), L(3, 4), "File" as const]) expect(targetOf(a, text)).toBeNull();
    expect(targetOf(L(1, 1), null)).toBeNull();
  });

  it("says a comment in a few words", () => expect(gist("Shorter:\n```suggestion\na\n```")).toBe("Shorter: · Suggested change"));
});
