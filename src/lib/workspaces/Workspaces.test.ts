// U31: workspaces are created, renamed and deleted; selecting one scopes the inbox.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Workspaces from "./Workspaces.svelte";

function setup(workspaces: string[] = [], selected: string | null = null) {
  const saved: string[][] = [];
  const selections: (string | null)[] = [];
  render(Workspaces, {
    workspaces,
    selected,
    onchange: (names: string[]) => saved.push(names),
    onselect: (name: string | null) => selections.push(name),
  });
  return { saved, selections };
}

describe("U31: Workspaces view", () => {
  it("creates a named workspace", async () => {
    const { saved } = setup();
    await fireEvent.input(screen.getByLabelText("New workspace"), { target: { value: "  Api  " } });
    await fireEvent.click(screen.getByRole("button", { name: "Create" }));
    expect(saved).toEqual([["Api"]]);
    expect(screen.getByRole("button", { name: "Api" })).toBeTruthy();
  });

  it("refuses a duplicate name (case-insensitive)", async () => {
    const { saved } = setup(["Api"]);
    await fireEvent.input(screen.getByLabelText("New workspace"), { target: { value: "api" } });
    await fireEvent.click(screen.getByRole("button", { name: "Create" }));
    expect(saved).toEqual([]);
    expect(screen.getByRole("alert").textContent).toContain("already exists");
  });

  it("renames a workspace", async () => {
    const { saved } = setup(["Api", "Web"]);
    await fireEvent.click(screen.getAllByRole("button", { name: "Rename" })[0]);
    await fireEvent.input(screen.getByLabelText("Rename Api"), { target: { value: "Core" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save name" }));
    expect(saved).toEqual([["Core", "Web"]]);
  });

  it("deletes a workspace", async () => {
    const { saved } = setup(["Api", "Web"]);
    await fireEvent.click(screen.getAllByRole("button", { name: "Delete" })[1]);
    expect(saved).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Confirm delete" }));
    expect(saved).toEqual([["Api"]]);
  });

  it("selecting a workspace scopes the inbox to it", async () => {
    const { selections } = setup(["Api"]);
    await fireEvent.click(screen.getByRole("button", { name: "Api" }));
    expect(selections).toEqual(["Api"]);
  });
});
