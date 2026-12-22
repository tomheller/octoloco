// G3, W8, W9: w on a focused row confirms, then shows progress, then ready;
// Esc during progress cancels.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";

const invoked = vi.hoisted(() => [] as Array<[string, unknown]>);
vi.mock("@tauri-apps/api/core", async (orig) => ({
  ...(await orig<typeof import("@tauri-apps/api/core")>()),
  invoke: async (cmd: string, args: unknown) => {
    invoked.push([cmd, args]);
    return null;
  },
}));
import App from "../../App.svelte";
import { inboxRow } from "../inbox/fixtures";
import { mockApi } from "../shell/mockApi";
import { planFor, stepFor } from "./openFlow";

const A = inboxRow({ node_id: "PR_A", number: 11, title: "Fix login redirect", repo_full_name: "acme/web" });
const SETTINGS = { worktree_root: "/home/me/code" };

async function ready() {
  const api = mockApi();
  api.settings = { ...api.settings, ...SETTINGS };
  api.inbox = { rows: { NeedsMe: [A], Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
  render(App, { api });
  await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
  await fireEvent.keyDown(window, { key: "j" });
  return api;
}

const w = () => fireEvent.keyDown(window, { key: "w" });
const dialog = () => screen.findByRole("dialog", { name: "Open worktree" });

describe("W8, W9, G3: open-in-worktree flow", () => {
  it("clause 1: w on a focused row shows the confirmation with the target path", async () => {
    await ready();
    await w();
    const d = await dialog();
    expect(within(d).getByTestId("open-path").textContent).toContain("/home/me/code/acme/web.worktrees/pr-11");
    expect(within(d).getByTestId("open-fetch").textContent).toContain("origin");
  });

  it("clause 2: confirming shows progress fed by the worktree events, then ready", async () => {
    const api = await ready();
    let finish!: () => void;
    api.openWorktreeImpl = (prId) =>
      new Promise((res) => {
        finish = () => res({ ok: { id: 1, pr_id: prId, path: "/home/me/code/acme/web.worktrees/pr-11", branch: "b", head_sha: "h", created_at: "t", pr_closed: false, managed: true, repo: "acme/web", contributed: false } });
      });
    await w();
    await fireEvent.click(await screen.findByRole("button", { name: "Open" }));
    await waitFor(() => expect(api.openWorktreeCalls).toEqual(["PR_A"]));
    const path = "/home/me/code/acme/web.worktrees/pr-11";
    api.emitWorktreeProgress({ pr_id: "PR_A", step: "Started", path, line: null });
    api.emitWorktreeProgress({ pr_id: "OTHER", step: "Line", path: null, line: "not mine" });
    api.emitWorktreeProgress({ pr_id: "PR_A", step: "Line", path: null, line: "Receiving objects: 50%" });
    await waitFor(() => expect(screen.getAllByRole("listitem").map((li) => li.getAttribute("data-kind"))).toEqual(["started", "line"]));
    expect(screen.queryByText(/not mine/)).toBeNull();
    api.emitWorktreeProgress({ pr_id: "PR_A", step: "Done", path, line: null });
    finish();
    expect(await screen.findByText("Worktree ready")).toBeTruthy();
  });

  it("clause 3: Esc during progress calls cancel", async () => {
    const api = await ready();
    api.openWorktreeImpl = () => new Promise(() => {});
    await w();
    await fireEvent.click(await screen.findByRole("button", { name: "Open" }));
    await waitFor(() => expect(api.openWorktreeCalls).toEqual(["PR_A"]));
    api.emitWorktreeProgress({ pr_id: "PR_A", step: "Started", path: "/p", line: null });
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(api.cancelOpenWorktreeCalls).toEqual(["PR_A"]));
  });

  it.each([
    ["Editor", "Editor"],
    ["Terminal", "Terminal"],
  ] as const)("choosing %s launches the new worktree there", async (label, target) => {
    const api = await ready();
    await w();
    await dialog();
    await fireEvent.click(screen.getByRole("radio", { name: label }));
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => expect(api.launchWorktreeCalls).toEqual([["/wt/PR_A", target]]));
  });

  it("choosing Claude opens a Claude Code session in the new worktree with the review prompt", async () => {
    const api = await ready();
    invoked.length = 0;
    await w();
    await dialog();
    await fireEvent.click(screen.getByRole("radio", { name: "Claude" }));
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => expect(invoked.length).toBe(1));
    const [cmd, args] = invoked[0] as [string, { url: string }];
    expect(cmd).toBe("plugin:opener|open_url");
    const u = new URL(args.url);
    expect(u.protocol).toBe("claude:");
    expect(u.searchParams.get("folder")).toBe("/wt/PR_A");
    expect(u.searchParams.get("q")).toBe(`/code-review ${A.url}`);
    expect(api.launchWorktreeCalls).toEqual([]);
  });

  it("Esc on the confirmation closes it without opening", async () => {
    const api = await ready();
    await w();
    await dialog();
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Open worktree" })).toBeNull());
    expect(api.openWorktreeCalls).toEqual([]);
  });

  it("planFor puts the worktree next to the clone, or where the clone would be", () => {
    expect(planFor("acme/web", 7, SETTINGS)?.path).toBe("/home/me/code/acme/web.worktrees/pr-7");
    expect(planFor("acme/web", 7, SETTINGS, "/src/elsewhere/web/")?.path).toBe("/src/elsewhere/web.worktrees/pr-7");
    expect(planFor("acme/web", 7, SETTINGS)?.fetch.refspec).toBe("+refs/pull/7/head:refs/heads/octoloco/pr-7");
    expect(planFor("acme/..", 7, SETTINGS)).toBeNull();
    expect(planFor("acme", 7, SETTINGS)).toBeNull();
  });

  it("stepFor maps each event step", () => {
    expect(stepFor({ pr_id: "p", step: "Fetching" })).toEqual({ kind: "line", text: "Fetching from origin" });
    expect(stepFor({ pr_id: "p", step: "Done", path: "/x" })).toEqual({ kind: "done", path: "/x" });
    expect(stepFor({ pr_id: "p", step: "Line", line: null })).toBeNull();
  });
});
