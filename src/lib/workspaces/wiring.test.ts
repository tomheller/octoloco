// U31, U32, S16: the Workspaces view on the real App path. Selecting a workspace
// limits the inbox to its repos; the view lists stored workspaces in the sidebar;
// a repo's ignore toggle calls set_repo_ignored and a failure shows plain text.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { inboxRow } from "../inbox/fixtures";
import { mockApi } from "../shell/mockApi";

const WEB = inboxRow({ node_id: "PR_WEB", number: 1, title: "Web fix", repo_id: 1, repo_full_name: "acme/web" });
const API = inboxRow({ node_id: "PR_API", number: 2, title: "Api fix", repo_id: 2, repo_full_name: "acme/api" });

async function ready() {
  const api = mockApi();
  api.workspaces = [{ id: 7, name: "Frontend" }, { id: 8, name: "Backend" }];
  api.workspaceRepos = [{ repo_id: 1, full_name: "acme/web", muted: false }, { repo_id: 2, full_name: "acme/api", muted: false }];
  api.workspaceReposById = {
    7: [{ repo_id: 1, full_name: "acme/web", muted: false }],
    8: [{ repo_id: 2, full_name: "acme/api", muted: false }],
  };
  api.inbox = { rows: { NeedsMe: [WEB, API], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
  render(App, { api });
  await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(2));
  return api;
}

const titles = () => screen.queryAllByTestId("inbox-row").map((r) => within(r).queryByText(/fix/)?.textContent);

describe("workspaces wiring: the Workspaces view in the app", () => {
  it("the sidebar Workspaces entry shows the stored workspaces", async () => {
    await ready();
    await waitFor(() => expect(screen.getAllByTestId("sidebar-workspace").map((b) => b.textContent?.trim())).toEqual(["Frontend", "Backend"]));
  });

  it("selecting a workspace limits the inbox to its repos", async () => {
    const api = await ready();
    await fireEvent.click(await screen.findByRole("button", { name: "Frontend" }));
    await waitFor(() => expect(titles()).toEqual(["Web fix"]));
    expect(api.calls.listWorkspaceRepos).toContain(7);
    await fireEvent.click(screen.getByRole("button", { name: "Backend" }));
    await waitFor(() => expect(titles()).toEqual(["Api fix"]));
    await fireEvent.click(screen.getByRole("button", { name: "Backend" }));
    await waitFor(() => expect(titles()).toEqual(["Web fix", "Api fix"]));
  });

  it("the snoozed badge counts the snoozed PRs of the selected workspace", async () => {
    const api = mockApi();
    api.workspaces = [{ id: 7, name: "Frontend" }];
    api.workspaceReposById = { 7: [{ repo_id: 1, full_name: "acme/web", muted: false }] };
    api.inbox = { rows: { NeedsMe: [], Pinned: [], Waiting: [], Done: [], Snoozed: [WEB, API] }, tally: { needs_me: 0, pinned: 0, waiting: 0, done: 0, snoozed: 2 } };
    render(App, { api });
    const entry = await screen.findByRole("link", { name: "Snoozed" });
    await waitFor(() => expect(entry.textContent).toContain("2"));
    await fireEvent.click(await screen.findByRole("button", { name: "Frontend" }));
    await waitFor(() => expect(entry.textContent).toContain("1"));
  });

  it("selecting in the Workspaces view scopes the inbox and the mute panel lists that workspace's repos", async () => {
    const api = await ready();
    await fireEvent.click(screen.getByRole("button", { name: "Workspaces" }));
    const view = await screen.findByRole("heading", { name: "Workspaces" });
    const section = view.closest("section")!;
    await fireEvent.click(within(section).getByRole("button", { name: "Backend" }));
    await waitFor(() => expect(screen.getByLabelText("Mute acme/api")).toBeTruthy());
    expect(screen.queryByLabelText("Mute acme/web")).toBeNull();
    expect(api.calls.listWorkspaceRepos).toContain(8);
  });

  it("toggling a repo's ignore calls set_repo_ignored", async () => {
    const api = await ready();
    await fireEvent.click(screen.getByRole("button", { name: "Workspaces" }));
    await fireEvent.click(await screen.findByLabelText("Ignore acme/web"));
    await waitFor(() => expect(api.setRepoIgnoredCalls).toEqual([[1, true]]));
    await fireEvent.click(screen.getByLabelText("Ignore acme/web"));
    await waitFor(() => expect(api.setRepoIgnoredCalls).toEqual([[1, true], [1, false]]));
  });

  it("a failed ignore shows plain text and leaves the box as it was", async () => {
    const api = await ready();
    api.setRepoIgnoredImpl = async () => ({ error: "Database" });
    await fireEvent.click(screen.getByRole("button", { name: "Workspaces" }));
    const box = (await screen.findByLabelText("Ignore acme/web")) as HTMLInputElement;
    await fireEvent.click(box);
    expect((await screen.findByRole("alert")).textContent).toContain("Couldn't save the repo ignore");
    expect(box.checked).toBe(false);
  });

  it("stored ignored true renders the Ignore box checked on mount", async () => {
    const api = mockApi();
    api.workspaceRepos = [{ repo_id: 1, full_name: "acme/web", muted: false, ignored: true }];
    render(App, { api });
    await fireEvent.click(await screen.findByRole("button", { name: "Workspaces" }));
    const box = (await screen.findByLabelText("Ignore acme/web")) as HTMLInputElement;
    await waitFor(() => expect(box.checked).toBe(true));
  });

  it("stored ignored false renders the Ignore box unchecked on mount", async () => {
    const api = mockApi();
    api.workspaceRepos = [{ repo_id: 1, full_name: "acme/web", muted: false, ignored: false }];
    render(App, { api });
    await fireEvent.click(await screen.findByRole("button", { name: "Workspaces" }));
    const box = (await screen.findByLabelText("Ignore acme/web")) as HTMLInputElement;
    expect(box.checked).toBe(false);
  });
});
