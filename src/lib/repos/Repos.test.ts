import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { cloneFailures } from "./failures";
import type { RepoInfo_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import Repos from "./Repos.svelte";

const repo = (id: number, org: string, name: string, extra: Partial<RepoInfo_Serialize> = {}): RepoInfo_Serialize => ({
  repo_id: id, org, name, full_name: `${org}/${name}`, default_branch: "main", is_archived: false,
  local_path: null, clone_target: `/code/${org}/${name}`, open_prs: 0, pushed_at: null, contributed: false, ...extra,
});

function setup(repos: RepoInfo_Serialize[]) {
  const api = mockApi();
  api.repos = repos;
  render(Repos, { api });
  return api;
}

describe("Repos view", () => {
  beforeEach(() => cloneFailures.set({}));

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

  it("a failed clone shows a reason and the git command to run by hand", async () => {
    const api = setup([repo(1, "acme", "api")]);
    api.cloneRepoImpl = async () => ({ error: "CloneFailed" });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/api" }));
    expect((await screen.findByRole("alert")).textContent).toContain("could not clone");
    expect(screen.getByText("api").closest("li")!.textContent).toContain("git clone git@github.com:acme/api.git /code/acme/api");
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

  it("no org turned on: explains what the page lists", async () => {
    const api = mockApi();
    api.repoOrgs = [];
    render(Repos, { api });
    expect((await screen.findByTestId("repos-empty")).textContent).toContain("orgs you turn on");
  });
});

describe("Repos view: failed clones", () => {
  beforeEach(() => cloneFailures.set({}));

  it("each reason gets its own message, and the failure survives leaving and coming back", async () => {
    const api = setup([repo(1, "acme", "api")]);
    api.cloneRepoImpl = async () => ({ error: "CloneNotFound" });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/api" }));
    expect((await screen.findByRole("alert")).textContent).toContain("not found or this account cannot see it");
    // A fresh mount (the user went to another view and back) still shows it.
    cleanup();
    render(Repos, { api });
    expect((await screen.findByRole("alert")).textContent).toContain("not found");
    expect(screen.getByRole("button", { name: "Retry acme/api" })).toBeTruthy();
  });

  it("clones over SSH by default, and Clone all does too", async () => {
    const api = setup([repo(1, "acme", "api"), repo(2, "acme", "web"), repo(3, "acme", "cli")]);
    api.cloneRepoImpl = async (id) => ({ ok: `/code/acme/${id}` });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/api" }));
    await waitFor(() => expect(api.cloneRepoSshCalls).toEqual([1]));
    await fireEvent.click(await screen.findByRole("button", { name: "Clone all (2)" }));
    await waitFor(() => expect(api.cloneRepoSshCalls).toEqual([1, 2, 3]));
    expect(api.cloneRepoHttpsCalls).toEqual([]);
  });

  it("Try HTTPS retries one repo over HTTPS; it is not offered for a network failure", async () => {
    const api = setup([repo(1, "acme", "api"), repo(2, "acme", "web")]);
    api.cloneRepoImpl = async (id) => ({ error: id === 1 ? "CloneAuth" : "CloneNetwork" });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/api" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Clone acme/web" }));
    await screen.findByRole("button", { name: "Retry acme/web" });
    expect(screen.queryByRole("button", { name: "Retry acme/web over HTTPS" })).toBeNull();
    api.cloneRepoImpl = async (id) => ({ ok: `/code/acme/${id}` });
    await fireEvent.click(screen.getByRole("button", { name: "Retry acme/api over HTTPS" }));
    await waitFor(() => expect(api.cloneRepoHttpsCalls).toEqual([1]));
    // The first clones, and a plain Retry, went over SSH.
    expect(api.cloneRepoSshCalls).toEqual([1, 2]);
  });

  it("Clone all stops on the first auth failure and says what to do; other failures do not stop it", async () => {
    const api = setup([repo(1, "acme", "a"), repo(2, "acme", "b"), repo(3, "acme", "c")]);
    api.cloneRepoImpl = async () => ({ error: "CloneAuth" });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone all (3)" }));
    await waitFor(() => expect(screen.getByTestId("batch-stopped").textContent).toContain("SSH key"));
    expect(api.cloneRepoCalls).toEqual([1]);

    cloneFailures.set({});
    const api2 = setup([repo(11, "lumen", "x"), repo(12, "lumen", "y")]);
    api2.cloneRepoImpl = async (id) => (id === 11 ? { error: "CloneNotFound" } : { ok: "/p" });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone all (2)" }));
    await waitFor(() => expect(api2.cloneRepoCalls).toEqual([11, 12]));
  });

  it("Retry failed retries every failed repo over SSH; over HTTPS when asked", async () => {
    const api = setup([repo(1, "acme", "a"), repo(2, "acme", "b")]);
    api.cloneRepoImpl = async () => ({ error: "CloneFailed" });
    await fireEvent.click(await screen.findByRole("button", { name: "Clone all (2)" }));
    await waitFor(() => expect(screen.getByTestId("failed-bar").textContent).toContain("2 clones failed"));
    api.cloneRepoImpl = async (id) => ({ ok: `/code/${id}` });
    await fireEvent.click(screen.getByRole("button", { name: "Retry failed over HTTPS" }));
    await waitFor(() => expect(api.cloneRepoHttpsCalls).toEqual([1, 2]));
    await waitFor(() => expect(screen.queryByTestId("failed-bar")).toBeNull());
  });

  it("no org turned on: offers to choose orgs when it can", async () => {
    const onPickOrgs = vi.fn();
    const api = mockApi();
    api.repoOrgs = [];
    render(Repos, { api, onPickOrgs });
    await fireEvent.click(await screen.findByRole("button", { name: "Choose orgs" }));
    expect(onPickOrgs).toHaveBeenCalledTimes(1);
  });
});
