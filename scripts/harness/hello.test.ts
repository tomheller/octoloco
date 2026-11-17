// K7 (#39): smoke test for the frontend harness. A Svelte 5 component
// renders in jsdom, reacts to a click, and is cleaned up between tests.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Hello from "./Hello.svelte";

describe("frontend test harness (K7, #39)", () => {
  /// clause 1 (#39): pnpm test runs a Svelte component test in jsdom.
  it("clause 1: runs in a jsdom environment", () => {
    expect(navigator.userAgent).toContain("jsdom");
    expect(document.body).toBeInstanceOf(HTMLElement);
  });

  /// clause 3 (#39): a broken component fails this test, so the gate fails.
  it("clause 3: renders props and reacts to a click", async () => {
    render(Hello, { name: "octoloco" });
    expect(screen.getByRole("heading").textContent).toBe("Hello octoloco");
    const button = screen.getByRole("button");
    expect(button.textContent).toBe("clicked 0");
    await fireEvent.click(button);
    await fireEvent.click(button);
    expect(button.textContent).toBe("clicked 2");
  });

  it("cleans up the DOM between tests", () => {
    expect(document.body.innerHTML).toBe("");
  });
});
