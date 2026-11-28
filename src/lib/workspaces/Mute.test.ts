// U32: a repo can be muted inside a workspace; a muted repo leaves the inbox.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Mute, { inboxWithoutMuted } from "./Mute.svelte";
import Inbox from "../inbox/Inbox.svelte";
import { inboxRow } from "../inbox/fixtures";
import { createInboxScreen } from "../inbox/screen";
import { rowKey } from "../inbox/virtual";
import { mockApi } from "../shell/mockApi";

const NOW = Date.parse("2026-11-18T13:00:00Z");

const repos = [
  { full_name: "acme/api", org: "acme" },
  { full_name: "acme/web", org: "acme" },
  { full_name: "octo/tools", org: "octo" },
];

describe("U32: mute repos and toggle orgs", () => {
  it("muting a repo reports it, and the repo shows as muted", async () => {
    const calls: [string, boolean][] = [];
    render(Mute, {
      repos,
      orgs: ["acme", "octo"],
      included: ["acme", "octo"],
      muted: [],
      onmute: (name: string, on: boolean) => calls.push([name, on]),
    });
    await fireEvent.click(screen.getByLabelText("Mute acme/web"));
    expect(calls).toEqual([["acme/web", true]]);
  });

  it("an already muted repo is shown checked", () => {
    render(Mute, { repos, orgs: ["acme"], included: ["acme"], muted: ["ACME/API"] });
    expect((screen.getByLabelText("Mute acme/api") as HTMLInputElement).checked).toBe(true);
    expect((screen.getByLabelText("Mute acme/web") as HTMLInputElement).checked).toBe(false);
  });

  it("toggling an org reports the new state", async () => {
    const calls: [string, boolean][] = [];
    render(Mute, { repos, orgs: ["acme", "octo"], included: ["acme", "octo"], ontoggle: (o: string, on: boolean) => calls.push([o, on]) });
    await fireEvent.click(screen.getByLabelText("octo"));
    expect(calls).toEqual([["octo", false]]);
  });

  it("a muted repo is excluded from the inbox rows", () => {
    const rows = [...repos, { full_name: "Acme/Api", org: "acme" }];
    const kept = inboxWithoutMuted(rows, ["acme/api"]);
    expect(kept.map((r) => r.full_name)).toEqual(["acme/web", "octo/tools"]);
    expect(inboxWithoutMuted(rows, [])).toHaveLength(4);
  });

  it("the inbox leaves a muted repo's rows out of the list it shows", async () => {
    const kept = inboxRow({ node_id: "PR_KEEP", number: 1, title: "Kept", repo_full_name: "acme/web" });
    const muted = inboxRow({ node_id: "PR_MUTED", number: 2, title: "Muted", repo_full_name: "acme/api" });
    const api = mockApi();
    api.inbox = { rows: { NeedsMe: [kept, muted], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0 } };
    const store = createInboxScreen(api);
    await store.refresh();

    const { unmount } = render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 600 });
    expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_MUTED")}"]`)).not.toBeNull();
    unmount();

    render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 600, muted: ["acme/api"] });
    expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_MUTED")}"]`)).toBeNull();
    expect(document.querySelector(`[data-key="${rowKey("NeedsMe", "PR_KEEP")}"]`)).not.toBeNull();
  });
});
