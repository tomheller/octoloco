// With a PR open beside the list (split view) the header drops the progress
// bar to save room, but the Review session button must stay: it was once
// hidden along with the whole right side of the header, leaving no way in to
// a review session or the time-boxed plan (U21, U46).
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const source = readFileSync("src/lib/inbox/Inbox.svelte", "utf8");

/** The selectors of the rule that hides things in split view. */
function splitHideSelectors(): string[] {
  const m = source.match(/((?:\s*\.split [^,{]+,)+\s*\.split [^,{]+)\{\s*display:\s*none;/);
  return m ? m[1].split(",").map((s) => s.trim()) : [];
}

describe("the inbox header in split view", () => {
  it("hides the progress bar but not the container holding the Review session button", () => {
    const hidden = splitHideSelectors();
    expect(hidden).toContain(".split .progress");
    expect(hidden).not.toContain(".split .head-side");
  });

  it("keeps the Review session button inside that container", () => {
    const side = source.slice(source.indexOf('<div class="head-side">'));
    expect(side.slice(0, side.indexOf("</div>\n      {/if}"))).toContain("Review session");
  });
});
