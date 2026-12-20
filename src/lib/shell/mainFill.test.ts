// The inbox fills the main area by position, not by a percentage height: a
// stretched flex item is not a definite height in every WebView (WebKitGTK),
// and the inbox then grew with its content, so the whole pane scrolled and the
// hint bar and the session's Start and Close buttons left the screen.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const shell = readFileSync("src/lib/shell/Shell.svelte", "utf8");
const session = readFileSync("src/lib/inbox/ReviewSession.svelte", "utf8");

describe("the main area", () => {
  it("is the positioning context the inbox fills", () => {
    expect(shell).toMatch(/\.main\s*\{[^}]*position:\s*relative/);
    expect(shell).toMatch(/\.main > :global\(\.inbox\)\s*\{[^}]*position:\s*absolute[^}]*inset:\s*0/);
  });

  it("pins the session's Start button to the bottom of the panel", () => {
    expect(session).toMatch(/\.foot\s*\{[^}]*margin-top:\s*auto/);
  });
});
