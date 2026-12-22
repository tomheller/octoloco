// S17, W12, U53: every enabled org has its place in the Repos view, and one
// without repos says why.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import type { AccountInfo, RepoInfo_Serialize, RepoOrg } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { namesOf } from "./orgNotes";
import Repos from "./Repos.svelte";

const repo = (id: number, org: string, name: string): RepoInfo_Serialize => ({
  repo_id: id, org, name, full_name: `${org}/${name}`, default_branch: "main", is_archived: false,
  local_path: null, clone_target: `/code/${org}/${name}`, open_prs: 0, pushed_at: null, contributed: false,
});
const org = (login: string, status: RepoOrg["status"] = "Loaded", over: Partial<RepoOrg> = {}): RepoOrg => ({ login, enabled: true, status, error: null, ...over });

function setup(orgs: RepoOrg[], repos: RepoInfo_Serialize[] = [], props: Record<string, unknown> = {}) {
  const api = mockApi();
  api.repoOrgs = orgs;
  api.repos = repos;
  render(Repos, { api, ...props });
  return api;
}
const section = (login: string) => screen.getAllByTestId("repos-org").find((o) => o.dataset.org === login)!;

describe("Repos view: orgs", () => {
  beforeEach(() => localStorage.clear());

  it("lists enabled orgs without repos too, each with its own reason", async () => {
    const api = setup(
      [org("acme"), org("big", "Failed", { error: "Forbidden" }), org("empty"), org("new", "NotLoaded"), org("slow", "Loading")],
      [repo(1, "acme", "api")],
    );
    await waitFor(() => expect(screen.getAllByTestId("repos-org").map((o) => o.dataset.org)).toEqual(["acme", "big", "empty", "new", "slow"]));
    expect(section("big").textContent).toContain("single sign-on");
    expect(section("empty").textContent).toContain("no repos here");
    expect(section("new").textContent).toContain("not been read");
    expect(section("slow").textContent).toContain("Reading its repos");
    await fireEvent.click(within(section("big")).getByRole("button", { name: "Try again" }));
    // Opening the view reads what is due; the button reads everything.
    expect(api.refreshRepoCatalogCalls).toEqual([false, true]);
  });

  it("shows an org's repos as soon as they are stored", async () => {
    const api = setup([org("acme", "Loading")]);
    await screen.findByText(/Reading its repos/);
    api.repoOrgs = [org("acme")];
    api.repos = [repo(1, "acme", "api")];
    api.emitRepoCatalog({ org: "acme", status: "Loaded" });
    expect((await screen.findByTestId("repo-row")).dataset.repo).toBe("acme/api");
  });

  it("names the orgs that are off and the accounts that are not synced", async () => {
    const account = (login: string, over: Partial<AccountInfo>): AccountInfo => ({ login, active: false, enabled: false, signed_in: true, orgs: [], ...over });
    setup([org("acme"), org("lumen", "NotLoaded", { enabled: false })], [repo(1, "acme", "api")], {
      onPickOrgs: () => {},
      accounts: [account("me", { active: true }), account("me-work", {}), account("gone", { signed_in: false })],
    });
    const off = await screen.findByTestId("repos-off");
    expect(off.textContent).toContain("not listed: lumen");
    expect(off.textContent).toContain("missing: me-work");
    expect(off.textContent).not.toContain("gone");
    expect(screen.queryByText("lumen")).toBeNull();
  });

  it("a filter hides orgs without a match and says when nothing matches", async () => {
    setup([org("acme"), org("empty")], [repo(1, "acme", "api")]);
    await screen.findByTestId("repo-row");
    const box = screen.getByLabelText("Filter repos");
    await fireEvent.input(box, { target: { value: "api" } });
    expect(screen.getAllByTestId("repos-org")).toHaveLength(1);
    await fireEvent.input(box, { target: { value: "zzz" } });
    expect(screen.getByTestId("repos-no-match")).toBeTruthy();
  });

  it("shortens a long list of names", () => {
    expect(namesOf(["a", "b"])).toBe("a, b");
    expect(namesOf(["a", "b", "c", "d", "e", "f", "g", "h"])).toBe("a, b, c, d, e, f and 2 more");
  });
});
