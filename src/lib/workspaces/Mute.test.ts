// U32: a repo can be muted inside a workspace; a muted repo leaves the inbox.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import Mute, { inboxWithoutMuted } from "./Mute.svelte";
import Inbox from "../inbox/Inbox.svelte";
import { inboxRow } from "../inbox/fixtures";
import { createInboxScreen } from "../inbox/screen";
import { rowKey } from "../inbox/virtual";
import { mockApi } from "../shell/mockApi";

const NOW = Date.parse("2026-11-18T13:00:00Z");

function workspace(api: ReturnType<typeof mockApi>) {
  api.workspaceRepos = [
    { repo_id: 1, full_name: "acme/api", muted: false },
    { repo_id: 2, full_name: "acme/web", muted: false },
    { repo_id: 3, full_name: "octo/tools", muted: false },
  ];
  return api;
}

describe("U32: mute repos and toggle orgs", () => {
  it("toggling a repo calls the backend mute command and shows it checked", async () => {
    const api = workspace(mockApi());
    render(Mute, { api, workspaceId: 1, orgs: ["acme"], included: ["acme"] });
    const box = (await screen.findByLabelText("Mute acme/web")) as HTMLInputElement;
    await fireEvent.click(box);
    await waitFor(() => expect(api.calls.setRepoMuted).toEqual([[2, true]]));
    expect(box.checked).toBe(true);
  });

  it("a saved mute is still there after the panel remounts", async () => {
    const api = workspace(mockApi());
    const { unmount } = render(Mute, { api, workspaceId: 1, orgs: [], included: [] });
    await fireEvent.click(await screen.findByLabelText("Mute acme/api"));
    await waitFor(() => expect(api.workspaceRepos[0].muted).toBe(true));
    unmount();

    render(Mute, { api, workspaceId: 1, orgs: [], included: [] });
    expect(((await screen.findByLabelText("Mute acme/api")) as HTMLInputElement).checked).toBe(true);
    expect((screen.getByLabelText("Mute acme/web") as HTMLInputElement).checked).toBe(false);
  });

  it("a refused mute shows an error and the box goes back", async () => {
    const api = workspace(mockApi());
    api.setRepoMutedImpl = async () => ({ error: "Database" });
    render(Mute, { api, workspaceId: 1, orgs: [], included: [] });
    const box = (await screen.findByLabelText("Mute acme/web")) as HTMLInputElement;
    await fireEvent.click(box);
    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    expect(box.checked).toBe(false);
  });

  it("toggling an org reports the new state", async () => {
    const calls: [string, boolean][] = [];
    render(Mute, {
      api: mockApi(),
      workspaceId: 1,
      orgs: ["acme", "octo"],
      included: ["acme", "octo"],
      ontoggle: (o: string, on: boolean) => calls.push([o, on]),
    });
    await fireEvent.click(screen.getByLabelText("octo"));
    expect(calls).toEqual([["octo", false]]);
  });

  it("inboxWithoutMuted drops rows of a muted repo, ignoring case", () => {
    const rows = [
      { full_name: "acme/api" },
      { full_name: "acme/web" },
      { full_name: "octo/tools" },
      { full_name: "Acme/Api" },
    ];
    expect(inboxWithoutMuted(rows, ["acme/api"]).map((r) => r.full_name)).toEqual(["acme/web", "octo/tools"]);
    expect(inboxWithoutMuted(rows, [])).toHaveLength(4);
  });

  it("the inbox leaves a muted repo's rows out of the list it shows", async () => {
    const kept = inboxRow({ node_id: "PR_KEEP", number: 1, title: "Kept", repo_full_name: "acme/web" });
    const muted = inboxRow({ node_id: "PR_MUTED", number: 2, title: "Muted", repo_full_name: "acme/api" });
    const api = mockApi();
    api.inbox = { rows: { NeedsMe: [kept, muted], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    const store = createInboxScreen(api);
    await store.refresh();

    const { unmount } = render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 600 });
    expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_MUTED")}"]`)).not.toBeNull();
    unmount();

    render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 600, muted: ["acme/api"] });
    expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_MUTED")}"]`)).toBeNull();
    expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_KEEP")}"]`)).not.toBeNull();
  });

  it("the Mute panel is in the Workspaces view of the app, and muting a repo takes its rows off the inbox", async () => {
    const api = workspace(mockApi());
    const kept = inboxRow({ node_id: "PR_KEEP", number: 1, title: "Kept", repo_full_name: "acme/web" });
    const muted = inboxRow({ node_id: "PR_MUTED", number: 2, title: "Muted", repo_full_name: "acme/api" });
    api.inbox = { rows: { NeedsMe: [kept, muted], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    render(App, { api });

    await waitFor(() => expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_MUTED")}"]`)).not.toBeNull());
    await fireEvent.click(screen.getByRole("button", { name: /Workspaces/ }));
    const box = (await screen.findByLabelText("Mute acme/api")) as HTMLInputElement;
    await fireEvent.click(box);

    await waitFor(() => expect(api.calls.setRepoMuted).toEqual([[1, true]]));
    await fireEvent.click(screen.getByRole("link", { name: "Inbox" }));
    await waitFor(() => expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_MUTED")}"]`)).toBeNull());
    expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_KEEP")}"]`)).not.toBeNull();
  });
});
