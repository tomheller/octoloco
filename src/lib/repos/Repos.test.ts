import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import type { RepoInfo_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import Repos from "./Repos.svelte";

const repo = (id: number, org: string, name: string, extra: Partial<RepoInfo_Serialize> = {}): RepoInfo_Serialize => ({
  repo_id: id, org, name, full_name: `${org}/${name}`, default_branch: "main", is_archived: false,
  local_path: null, clone_target: `/code/${org}/${name}`, open_prs: 0, ...extra,
});

function setup(repos: RepoInfo_Serialize[]) {
  const api = mockApi();
  api.repos = repos;
  render(Repos, { api });
  return api;
}

describe("Repos view", () => {
  it("lists every repo by org with clone state, including repos with no open PR", async () => {
    setup([repo(1, "acme", "api", { open_prs: 2 }), repo(2, "acme", "web", { local_path: "/code/acme/web" }), repo(3, "lumen", "docs")]);
    await screen.findAllByTestId("repo-row");
    expect(screen.getAllByTestId("repos-org").map((o) => o.dataset.org)).toEqual(["acme", "lumen"]);
    expect(screen.getByTestId("repos-count").textContent).toBe("1 of 3 cloned");
    const web = screen.getByText("web").closest("li")!;
    expect(within(web).getByText("Cloned")).toBeTruthy();
    expect(web.textContent).toContain("/code/acme/web");
    const api = screen.getByText("api").closest("li")!;
    expect(api.textContent).toContain("2 open PRs");
    expect(api.textContent).toContain("/code/acme/api");
  });

  it("Clone clones one repo, then shows it as cloned", async () => {
    const api = setup([repo(1, "acme", "api")]);
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/api" }));
    await waitFor(() => expect(api.cloneRepoCalls).toEqual([1]));
    await waitFor(() => expect(screen.getByText("Cloned")).toBeTruthy());
    expect(screen.getByTestId("repos-count").textContent).toBe("1 of 1 cloned");
  });

  it("shows git's progress while cloning and a Cancel button that cancels", async () => {
    const api = setup([repo(1, "acme", "api")]);
    let finish!: () => void;
    api.cloneRepoImpl = () => new Promise((res) => (finish = () => res({ error: "Cancelled" })));
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/api" }));
    api.emitRepoClone({ repo_id: 1, step: "Line", path: null, line: "Receiving objects: 40%" });
    await waitFor(() => expect(screen.getByTestId("clone-progress").textContent).toContain("40%"));
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.cancelCloneRepoCalls).toEqual([1]);
    finish();
    await screen.findByRole("button", { name: "Clone acme/api" });
  });

  it("a failed clone shows a reason and the gh command to run by hand", async () => {
    const api = setup([repo(1, "acme", "api")]);
    api.cloneRepoImpl = async () => ({ error: "CloneFailed" });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/api" }));
    expect((await screen.findByRole("alert")).textContent).toContain("could not clone");
    expect(screen.getByText("api").closest("li")!.textContent).toContain("gh repo clone acme/api /code/acme/api");
  });

  it("Clone all clones the org's uncloned, non-archived repos one after another", async () => {
    const api = setup([repo(1, "acme", "a"), repo(2, "acme", "b", { is_archived: true }), repo(3, "acme", "c"), repo(4, "acme", "d", { local_path: "/x" })]);
    await fireEvent.click(await screen.findByRole("button", { name: "Clone all (2)" }));
    await waitFor(() => expect(api.cloneRepoCalls).toEqual([1, 3]));
  });

  it("the filter narrows the list; an empty catalog says why", async () => {
    setup([repo(1, "acme", "api"), repo(2, "acme", "web")]);
    await fireEvent.input(await screen.findByLabelText("Filter repos"), { target: { value: "we" } });
    expect(screen.getAllByTestId("repo-row")).toHaveLength(1);
  });

  it("no repos: explains they appear after the first sync", async () => {
    setup([]);
    expect((await screen.findByTestId("repos-empty")).textContent).toContain("first sync");
  });
});
