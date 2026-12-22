// U54: a click on an org in the sidebar narrows the inbox to it. U53: empty
// lists say what they are for and how to fill them.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { inboxRow } from "../inbox/fixtures";
import { mockApi, type MockApi } from "./mockApi";

const pr = (id: string, repo: string) => inboxRow({ node_id: id, title: `PR ${id}`, repo_full_name: repo });
const ORGS = ["acme", "lumen", "quiet"].map((login) => ({ login, enabled: true, personal: false }));

function boot(change: (api: MockApi) => void = () => {}) {
  const api = mockApi();
  api.db = ORGS.map((o) => ({ ...o }));
  api.inbox = {
    rows: { NeedsMe: [pr("A", "acme/web"), pr("B", "acme/api"), pr("C", "lumen/sdk")], Pinned: [], Waiting: [], Done: [] },
    tally: { needs_me: 3, pinned: 0, waiting: 0, done: 0, snoozed: 0 },
  };
  change(api);
  render(App, { api, updates: null, worktreesApi: { list: async () => [], remove: async () => {} } });
  return api;
}
const entry = async (login: string) => {
  await waitFor(() => expect(screen.getAllByTestId("sidebar-org").length).toBe(3));
  return screen.getAllByTestId("sidebar-org").find((e) => e.textContent?.includes(login))!;
};
const titles = () => screen.queryAllByTestId("row-title").map((t) => t.textContent);

describe("U54: org entries in the sidebar", () => {
  beforeEach(() => {
    localStorage.clear();
    localStorage.setItem("octoloco.firstRunDone", "1");
  });

  it("shows how many PRs need me per org; a click shows only that org, a second click shows all", async () => {
    boot();
    await waitFor(() => expect(titles()).toHaveLength(3));
    const acme = await entry("acme");
    expect(acme.querySelector(".count")?.textContent).toBe("2");
    expect((await entry("quiet")).querySelector(".count")).toBeNull();
    await fireEvent.click(acme);
    await waitFor(() => expect(titles().sort()).toEqual(["PR A", "PR B"]));
    expect(acme.getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByTestId("inbox-headline").textContent).toContain("2");
    await fireEvent.click(await entry("lumen"));
    await waitFor(() => expect(titles()).toEqual(["PR C"]));
    await fireEvent.click(await entry("lumen"));
    await waitFor(() => expect(titles()).toHaveLength(3));
  });

  it("from another screen the click opens the inbox", async () => {
    boot();
    await fireEvent.click(await screen.findByRole("link", { name: /Repos/ }));
    await screen.findByTestId("repos");
    await fireEvent.click(await entry("lumen"));
    await waitFor(() => expect(titles()).toEqual(["PR C"]));
    // Coming from elsewhere again, the same org is shown, not switched off.
    await fireEvent.click(screen.getByRole("link", { name: /Repos/ }));
    await screen.findByTestId("repos");
    expect((await entry("lumen")).getAttribute("aria-pressed")).toBe("false");
    await fireEvent.click(await entry("lumen"));
    await waitFor(() => expect(titles()).toEqual(["PR C"]));
  });

  it("an org with nothing for me says the filter hides the rest, and clears it", async () => {
    boot();
    await fireEvent.click(await entry("quiet"));
    expect((await screen.findByTestId("inbox-empty")).textContent).toContain("No PR matches");
    await fireEvent.click(screen.getByRole("button", { name: "Clear filters" }));
    await waitFor(() => expect(titles()).toHaveLength(3));
  });
});

describe("U53: empty pages", () => {
  beforeEach(() => {
    localStorage.clear();
    localStorage.setItem("octoloco.firstRunDone", "1");
  });
  const nav = (name: RegExp) => fireEvent.click(screen.getByRole("link", { name }));

  it("Pinned, Waiting and Done each say what lands there", async () => {
    boot();
    await waitFor(() => expect(titles()).toHaveLength(3));
    for (const [name, words] of [[/Pinned/, "press p"], [/Waiting/, "someone else"], [/Done/, "with e"]] as const) {
      await nav(name);
      await waitFor(() => expect(screen.getByTestId("inbox-empty").textContent).toContain(words));
    }
  });

  it("without an enabled org the inbox offers Choose orgs", async () => {
    boot((api) => {
      api.db = ORGS.map((o) => ({ ...o, enabled: false }));
      api.inbox = { rows: { NeedsMe: [], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 0, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    });
    await screen.findByRole("heading", { name: "Pick your orgs" }); // the app starts there
    await nav(/Inbox/);
    const empty = await screen.findByTestId("inbox-empty");
    expect(empty.textContent).toContain("No org is turned on");
    await fireEvent.click(empty.querySelector("button")!);
    await screen.findByRole("heading", { name: "Pick your orgs" });
  });

  it("before the first sync the inbox says so and can start one; after it, it is inbox zero", async () => {
    const api = boot((a) => {
      a.inbox = { rows: { NeedsMe: [], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 0, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    });
    await waitFor(() => expect(screen.getByTestId("inbox-empty").textContent).toContain("first sync"));
    await fireEvent.click(screen.getByRole("button", { name: "Sync now" }));
    expect(api.calls.refresh).toBe(1);
    api.emitDone({ ok: true, started_at: "2026-12-01T00:00:00Z", finished_at: "2026-12-01T00:00:01Z", error: null, orgs: [] } as never);
    await screen.findByTestId("inbox-zero");
  });

  it("Worktrees and Workspaces explain themselves", async () => {
    boot();
    await nav(/Worktrees/);
    expect((await screen.findByTestId("worktrees-empty")).textContent).toContain("press w");
    await fireEvent.click(screen.getByRole("button", { name: "Workspaces" }));
    expect((await screen.findByTestId("workspaces-empty")).textContent).toContain("narrows the inbox");
  });
});
