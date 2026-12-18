// W8: opening a worktree confirms its path, origin fetch and launch action,
// with the editor preselected.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import OpenConfirm from "./OpenConfirm.svelte";

const plan = {
  path: "/home/tom/worktrees/api/octoloco/pr-42",
  fetch: { remote: "origin", refspec: "+refs/pull/42/head:refs/heads/octoloco/pr-42" },
  launch: "editor" as const,
};

describe("W8: open worktree confirmation", () => {
  it("shows the path and the launch action from the plan", () => {
    render(OpenConfirm, { plan });
    expect(screen.getByTestId("open-path").textContent).toContain(plan.path);
    expect(screen.getByTestId("open-fetch").textContent).toContain("origin");
    expect(screen.getByTestId("open-fetch").textContent).toContain(plan.fetch.refspec);
    expect(screen.getByLabelText("Editor")).toBeTruthy();
    expect(screen.getByLabelText("Terminal")).toBeTruthy();
    expect(screen.getByLabelText("Claude")).toBeTruthy();
  });

  it("preselects the editor as the launch action", () => {
    render(OpenConfirm, { plan });
    expect((screen.getByLabelText("Editor") as HTMLInputElement).checked).toBe(true);
    expect((screen.getByLabelText("Terminal") as HTMLInputElement).checked).toBe(false);
  });

  it("confirms with the chosen launch action", async () => {
    const calls: unknown[] = [];
    render(OpenConfirm, { plan, onconfirm: (p: unknown) => calls.push(p) });
    await fireEvent.click(screen.getByLabelText("Terminal"));
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(calls).toEqual([{ ...plan, launch: "terminal" }]);
  });

  it("confirms with a Claude session in the worktree", async () => {
    const calls: unknown[] = [];
    render(OpenConfirm, { plan, onconfirm: (p: unknown) => calls.push(p) });
    await fireEvent.click(screen.getByLabelText("Claude"));
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(calls).toEqual([{ ...plan, launch: "claude" }]);
  });
});
