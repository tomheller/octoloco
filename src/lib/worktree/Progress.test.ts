// W9: worktree creation shows its progress lines in order; Esc calls cancel.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Progress from "./Progress.svelte";

const path = "/home/tom/worktrees/api/octoloco/pr-42";
const steps = [
  { kind: "started" as const, path },
  { kind: "line" as const, text: "Receiving objects: 10% (1/10)" },
  { kind: "line" as const, text: "Receiving objects: 100% (10/10)" },
  { kind: "done" as const, path },
];

describe("W9: worktree creation progress", () => {
  it("renders progress lines in the order they arrive", () => {
    render(Progress, { steps: steps.slice(0, 3) });
    const items = screen.getAllByRole("listitem");
    expect(items.map((li) => li.getAttribute("data-kind"))).toEqual(["started", "line", "line"]);
    expect(items[1].textContent).toContain("10% (1/10)");
    expect(items[2].textContent).toContain("100% (10/10)");
  });

  it("Esc calls the cancel command with the partial directory to remove", async () => {
    const cancelled: (string | null)[] = [];
    render(Progress, { steps: steps.slice(0, 2), oncancel: (p: string | null) => cancelled.push(p) });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(cancelled).toEqual([path]);
  });

  it("the cancel handler removes the partial directory it was given", async () => {
    const removed: string[] = [];
    const partial = new Set([path]);
    render(Progress, {
      steps: steps.slice(0, 2),
      oncancel: (p: string | null) => {
        if (p && partial.has(p)) {
          partial.delete(p);
          removed.push(p);
        }
      },
    });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(removed).toEqual([path]);
    expect(partial.size).toBe(0);
  });

  it("other keys do not cancel, and Esc after done does nothing", async () => {
    let cancels = 0;
    const { unmount } = render(Progress, { steps: steps.slice(0, 2), oncancel: () => cancels++ });
    await fireEvent.keyDown(window, { key: "Enter" });
    expect(cancels).toBe(0);
    unmount();
    render(Progress, { steps, oncancel: () => cancels++ });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(cancels).toBe(0);
  });
});
