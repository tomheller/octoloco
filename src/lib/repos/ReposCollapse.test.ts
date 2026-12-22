// Each org in the Repos view folds away, remembers it, and a filter never hides its own matches.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { RepoInfo_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { cloneFailures } from "./failures";
import Repos from "./Repos.svelte";

const repo = (id: number, org: string, name: string): RepoInfo_Serialize => ({
  repo_id: id, org, name, full_name: `${org}/${name}`, default_branch: "main", is_archived: false,
  local_path: null, clone_target: `/code/${org}/${name}`, open_prs: 0, pushed_at: null, contributed: false,
});
const ALL = [repo(1, "acme", "api"), repo(2, "acme", "web"), repo(3, "lumen", "docs"), repo(4, "zeta", "tools")];

function setup(repos = ALL) {
  const api = mockApi();
  api.repos = repos;
  render(Repos, { api });
  return api;
}
const rows = () => screen.queryAllByTestId("repo-row").map((r) => (r as HTMLElement).dataset.repo);
const orgButton = (org: string) => screen.getByRole("button", { name: org });

beforeEach(() => {
  localStorage.clear();
  cloneFailures.set({});
});
afterEach(() => cleanup());

describe("collapsible orgs", () => {
  it("every org starts open", async () => {
    setup();
    await waitFor(() => expect(rows()).toHaveLength(4));
    expect(orgButton("acme").getAttribute("aria-expanded")).toBe("true");
  });

  it("folding an org hides its repos and keeps its header and count", async () => {
    setup();
    await waitFor(() => expect(rows()).toHaveLength(4));
    await fireEvent.click(orgButton("acme"));
    expect(rows()).toEqual(["lumen/docs", "zeta/tools"]);
    expect(orgButton("acme").getAttribute("aria-expanded")).toBe("false");
    expect(screen.getAllByTestId("repos-org").map((o) => (o as HTMLElement).dataset.org)).toEqual(["acme", "lumen", "zeta"]);
    await fireEvent.click(orgButton("acme"));
    expect(rows()).toHaveLength(4);
  });

  it("remembers which orgs are folded the next time the view opens", async () => {
    setup();
    await waitFor(() => expect(rows()).toHaveLength(4));
    await fireEvent.click(orgButton("lumen"));
    cleanup();
    setup();
    await waitFor(() => expect(rows()).toHaveLength(3));
    expect(rows()).not.toContain("lumen/docs");
  });

  it("Collapse all and Expand all fold and open every org", async () => {
    setup();
    await waitFor(() => expect(rows()).toHaveLength(4));
    await fireEvent.click(screen.getByRole("button", { name: "Collapse all" }));
    expect(rows()).toEqual([]);
    expect((screen.getByRole("button", { name: "Collapse all" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Expand all" }));
    expect(rows()).toHaveLength(4);
  });

  it("a filter shows every match even in a folded org, and folding returns after it is cleared", async () => {
    setup();
    await waitFor(() => expect(rows()).toHaveLength(4));
    await fireEvent.click(orgButton("zeta"));
    expect(rows()).not.toContain("zeta/tools");
    await fireEvent.input(screen.getByLabelText("Filter repos"), { target: { value: "tools" } });
    expect(rows()).toEqual(["zeta/tools"]);
    await fireEvent.input(screen.getByLabelText("Filter repos"), { target: { value: "" } });
    expect(rows()).not.toContain("zeta/tools");
  });

  it("offers no Expand/Collapse all for a single org", async () => {
    setup([repo(1, "acme", "api")]);
    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(screen.queryByRole("button", { name: "Collapse all" })).toBeNull();
  });

  it("a folded org still clones all of its repos from its header", async () => {
    const api = setup();
    await waitFor(() => expect(rows()).toHaveLength(4));
    await fireEvent.click(orgButton("acme"));
    await fireEvent.click(screen.getByRole("button", { name: "Clone all (2)" }));
    await waitFor(() => expect(api.cloneRepoCalls).toEqual([1, 2]));
  });

  it("ignores a damaged saved state", async () => {
    localStorage.setItem("octoloco.repos.collapsed", "{not json");
    setup();
    await waitFor(() => expect(rows()).toHaveLength(4));
  });
});
