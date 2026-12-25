// U2, U11: "Changed since you last looked" card and Mark seen in the detail pane.
// U22: stack context in the detail pane, mounted from the inbox's cached PRs.

import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { Event_Serialize, InboxRow_Serialize } from "../bindings";
import { createKeymap } from "../keyboard/keymap";
import { mockApi } from "../shell/mockApi";
import { createViewedStore } from "../stores/viewed";
import { inboxRow, prDetail, prSummary } from "./fixtures";
import Inbox from "./Inbox.svelte";
import InboxDetail from "./InboxDetail.svelte";
import { createInboxScreen } from "./screen";

const A = "a".repeat(40);
const B = "b".repeat(40);
const C = "c".repeat(40);
const T0 = Date.UTC(2026, 10, 20, 9, 0);

function push(id: string, sha: string, at: string): Event_Serialize {
  return { id, kind: "COMMIT_PUSHED", actor_login: "alice", actor_is_bot: false, occurred_at: at, head_sha: sha, payload: null };
}
const EVENTS = [push("E1", A, "2026-11-18T09:00:00Z"), push("E2", B, "2026-11-19T09:00:00Z"), push("E3", C, "2026-11-20T09:00:00Z")];

async function open(lastViewed: string | null, head = C) {
  const persist = vi.fn();
  const viewed = createViewedStore({ now: () => T0, persist });
  const load = vi.fn(async () => ({ ok: prDetail({ events: EVENTS }) }));
  render(InboxDetail, { row: inboxRow({ node_id: "PR_D", head_sha: head, last_viewed_sha: lastViewed }), viewed, load });
  await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
  return { viewed, persist };
}

describe("U2/U11: changed since you last looked", () => {
  it("clause 1: new commits since last_viewed_sha show a card naming them", async () => {
    await open(A);
    expect(screen.getByTestId("changed-since")).toBeTruthy();
    expect(screen.getByTestId("changed-since-count").textContent).toBe("2 new commits");
    const names = screen.getAllByTestId("changed-since-commit").map((e) => e.textContent);
    expect(names).toEqual([`${B.slice(0, 7)} by alice`, `${C.slice(0, 7)} by alice`]);
  });

  it("clause 2: Mark seen hides the card and records the view through the viewed store", async () => {
    const { viewed, persist } = await open(A);
    await fireEvent.click(screen.getByTestId("mark-seen"));
    expect(screen.queryByTestId("changed-since")).toBeNull();
    expect(viewed.get("PR_D")?.last_viewed_sha).toBe(C);
    expect(persist).toHaveBeenCalledWith("PR_D", expect.objectContaining({ last_viewed_sha: C }));
  });

  it("clause 3: a PR with nothing new shows no card", async () => {
    await open(C);
    expect(screen.queryByTestId("changed-since")).toBeNull();
  });

  it("clause 3: a PR never viewed shows no card", async () => {
    await open(null);
    expect(screen.queryByTestId("changed-since")).toBeNull();
  });
});


const NOW = Date.parse("2026-11-18T13:00:00Z");

const rows: Record<string, InboxRow_Serialize> = {
  PR_P: inboxRow({ node_id: "PR_P", number: 1, title: "Parent PR", repo_full_name: "acme/app" }),
  PR_C: inboxRow({ node_id: "PR_C", number: 2, title: "Child PR", repo_full_name: "acme/app" }),
};
const summaries: Record<string, ReturnType<typeof prSummary>> = {
  PR_P: prSummary({ node_id: "PR_P", number: 1, title: "Parent PR", repo_full_name: "acme/app", head_ref: "feat-a", base_ref: "main" }),
  PR_C: prSummary({ node_id: "PR_C", number: 2, title: "Child PR", repo_full_name: "acme/app", head_ref: "feat-b", base_ref: "feat-a" }),
};
const load = vi.fn(async (id: string) => ({ ok: prDetail({ summary: summaries[id] }) }));

describe("U22: stack context in the detail pane", () => {
  it("clause 1: a PR based on another cached PR's head shows the parent", async () => {
    render(InboxDetail, { row: rows.PR_C, load, siblings: [rows.PR_P, rows.PR_C] });
    const stack = await screen.findByLabelText("Stack");
    expect(stack.textContent).toContain("Parent PR");
    expect(screen.getByRole("button", { name: /Parent PR/ })).toBeTruthy();
  });

  it("clause 1: no cached parent, no stack section", async () => {
    render(InboxDetail, { row: rows.PR_C, load, siblings: [rows.PR_C] });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    expect(screen.queryByLabelText("Stack")).toBeNull();
  });

  it("clause 2: activating the parent selects it in the inbox", async () => {
    const api = mockApi();
    api.inbox = { rows: { NeedsMe: [rows.PR_P, rows.PR_C] }, tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    const store = createInboxScreen(api);
    await store.refresh();
    const km = createKeymap({ platform: "other" });
    const opened: string[] = [];
    render(Inbox, { inbox: store.state, keymap: km, now: NOW, viewportHeight: 600, loadDetail: load, onopen: (id: string) => opened.push(id) });
    const child = screen.getAllByRole("option").find((o) => o.textContent?.includes("Child PR"))!;
    await fireEvent.click(child);
    await fireEvent.click(await screen.findByRole("button", { name: /Parent PR/ }));
    expect(opened).toEqual(["PR_C", "PR_P"]);
    const selected = screen.getAllByRole("option").filter((o) => o.getAttribute("aria-selected") === "true");
    expect(selected.map((o) => o.textContent).join(" ")).toContain("Parent PR");
    expect(screen.getByTestId("detail-slot").dataset.id).toBe("PR_P");
    km.dispose();
  });
});

describe("the PR link at the top of the detail", () => {
  it("is a link that opens the PR in the browser, without navigating the app", async () => {
    const opened: string[] = [];
    const load = vi.fn(async () => ({ ok: prDetail({}) }));
    const row = inboxRow({ node_id: "PR_D", url: "https://github.com/acme/api/pull/42" });
    render(InboxDetail, { row, load, open: async (u: string) => (opened.push(u), true) });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    const link = screen.getByTestId("detail-url").querySelector("a") as HTMLAnchorElement;
    expect(link.textContent).toBe("https://github.com/acme/api/pull/42");
    const ev = new MouseEvent("click", { bubbles: true, cancelable: true });
    link.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(true);
    expect(opened).toEqual(["https://github.com/acme/api/pull/42"]);
  });

  it("the overview facts sit in the Overview tab, after the header and actions", async () => {
    const load = vi.fn(async () => ({ ok: prDetail({}) }));
    render(InboxDetail, { row: inboxRow({ node_id: "PR_D" }), load });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    const panel = document.getElementById("panel-overview")!;
    expect(panel.contains(screen.getByTestId("detail-author"))).toBe(true);
    // The header stays above the tabs.
    expect(screen.getByTestId("detail-title").compareDocumentPosition(screen.getByRole("tablist")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});

describe("close button", () => {
  it("closes the detail through onback", async () => {
    const onback = vi.fn();
    render(InboxDetail, { row: inboxRow({ node_id: "PR_X" }), load: vi.fn(async () => ({ ok: prDetail({}) })), onback });
    await fireEvent.click(screen.getByTestId("detail-close"));
    expect(onback).toHaveBeenCalledOnce();
  });
});

describe("Open in Claude", () => {
  async function setup(local_path: string | null) {
    const openInClaude = vi.fn(async (_url: string) => true);
    const listRepos = vi.fn(async () => ({
      ok: [{ repo_id: 1, org: "acme", name: "api", full_name: "acme/api", default_branch: "main", is_archived: false, local_path, clone_target: "/x", open_prs: 1 }],
    }));
    const row = inboxRow({ node_id: "PR_C", repo_full_name: "acme/api", number: 42, url: "https://github.com/acme/api/pull/42" });
    render(InboxDetail, {
      row,
      load: vi.fn(async () => ({ ok: prDetail({ summary: prSummary({ node_id: "PR_C", repo_full_name: "acme/api", number: 42, url: row.url }) }) })),
      actionsApi: { ...mockApi(), listRepos } as never,
      openInClaude,
    });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    return openInClaude;
  }

  it("with a checkout, the link carries its folder and the /code-review prompt", async () => {
    localStorage.clear();
    const openInClaude = await setup("/home/me/code/acme/api");
    await waitFor(() => expect(screen.getByTestId("claude-folder").textContent).toContain("/home/me/code/acme/api"));
    await fireEvent.click(screen.getByTestId("open-in-claude"));
    const url = new URL(openInClaude.mock.calls[0][0]);
    expect(url.protocol).toBe("claude:");
    expect(url.searchParams.get("folder")).toBe("/home/me/code/acme/api");
    expect(url.searchParams.get("q")).toBe("/code-review https://github.com/acme/api/pull/42");
  });

  it("without a checkout, the button still shows and the link has no folder", async () => {
    localStorage.clear();
    const openInClaude = await setup(null);
    expect(screen.getByTestId("claude-folder").textContent).toContain("opens without a folder");
    await fireEvent.click(screen.getByTestId("open-in-claude"));
    const url = new URL(openInClaude.mock.calls[0][0]);
    expect(url.searchParams.has("folder")).toBe(false);
    expect(url.searchParams.get("q")).toBe("/code-review https://github.com/acme/api/pull/42");
  });
});

describe("detail refresh after a sync", () => {
  it("reads the stored detail again when the open PR's update time moves, keeping the pane while it loads", async () => {
    let release: () => void = () => {};
    const gate = new Promise<void>((r) => (release = r));
    const load = vi
      .fn()
      .mockResolvedValueOnce({ ok: prDetail({ events: EVENTS }) })
      .mockImplementationOnce(async () => {
        await gate;
        return { ok: prDetail({ events: EVENTS }) };
      });
    const row = inboxRow({ node_id: "PR_D", head_sha: C });
    const view = render(InboxDetail, { row, load });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    await view.rerender({ row: { ...row, ["remote_updated_at"]: "2099-01-01T00:00:00Z" }, load });
    await waitFor(() => expect(load).toHaveBeenCalledTimes(2));
    expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded");
    release();
  });
});

describe("U80, U81: the conversation in the detail pane", () => {
  const said = (id: string, at: string, fresh: boolean) => ({ id, author_login: "ann", body: "Hm", cut: false, at, review: null, url: null, fresh });
  const thread = { id: "T1", path: "a.ts", line: 1, is_resolved: true, is_outdated: false, fresh: 1, comments: [{ id: "C1", author_login: "ann", body: "x", url: null, created_at: "2026-12-02T10:00:00Z" }] };
  const review = (author_login: string, state: string) => ({ id: `R-${author_login}`, author_login, state, commit_sha: null, submitted_at: "2026-12-01T10:00:00Z" });
  async function show(own: boolean) {
    const api = mockApi();
    const detail = prDetail({
      summary: prSummary({ node_id: "PR_D", own, state: "OPEN", author_login: "tom", participants: [{ login: "bob", role: "REVIEWER", is_team: false }, { login: "eve", role: "REVIEW_REQUESTED", is_team: false }] }),
      reviews: [review("bob", "CHANGES_REQUESTED"), review("eve", "COMMENTED"), review("tom", "COMMENTED"), review("lint[bot]", "COMMENTED")],
      talk: { more: false, said: [said("s1", "2026-12-01T10:00:00Z", false), said("s2", "2026-12-02T10:00:00Z", true)] },
      threads: [thread],
    });
    render(InboxDetail, { row: inboxRow({ node_id: "PR_D" }), load: async () => ({ ok: detail }), actionsApi: api, viewed: createViewedStore() });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    return api;
  }

  it("says what is new, and that it was read once its tab is open", async () => {
    const api = await show(false);
    expect(screen.getAllByTestId("tab-new").map((e) => e.textContent)).toEqual(["1 new", "1 new"]);
    expect(api.talkCalls).toEqual([]);
    await fireEvent.click(screen.getByRole("tab", { name: /Conversation/ }));
    expect(screen.getByTestId("said-new").closest("li")!.dataset.id).toBe("s2");
    await fireEvent.click(screen.getByRole("tab", { name: /Review threads/ }));
    expect(screen.getByTestId("thread-new")).toBeTruthy();
    expect(screen.queryByTestId("tab-new")).toBeNull();
    expect(api.talkCalls).toEqual([["seen", "PR_D", null, "2026-12-02T10:00:00Z"], ["seen", "PR_D", "T1", "2026-12-02T10:00:00Z"]]);
  });

  it("asks a reviewer of my PR again, and nobody on another's", async () => {
    await show(false);
    expect(screen.queryByTestId("ask-again")).toBeNull();
    cleanup();
    const api = await show(true);
    // Not me, not a bot, not who is asked already.
    expect(screen.getAllByTestId("ask-again")).toHaveLength(1);
    expect(screen.getAllByTestId("reviewer-asked")).toHaveLength(1);
    api.talkImpl = async () => ({ error: "Refused" });
    await fireEvent.click(screen.getByTestId("ask-again"));
    expect((await screen.findByRole("alert")).textContent).toContain("access to this repo");
    api.talkImpl = async () => ({ ok: null });
    await fireEvent.click(screen.getByTestId("ask-again"));
    await waitFor(() => expect(screen.getAllByTestId("reviewer-asked")).toHaveLength(2));
    expect(api.talkCalls).toEqual([["ask", "PR_D", "bob"], ["ask", "PR_D", "bob"]]);
  });
});
