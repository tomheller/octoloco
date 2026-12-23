// U16, U30: the command palette is mounted in the app on Cmd/Ctrl+K.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "./App.svelte";
import { inboxRow, prDetail, prSummary } from "./lib/inbox/fixtures";
import { mockApi } from "./lib/shell/mockApi";

const A = inboxRow({ node_id: "PR_A", number: 11, title: "Fix login redirect", repo_full_name: "acme/web" });
const B = inboxRow({ node_id: "PR_B", number: 12, title: "Add billing page", repo_full_name: "acme/api" });
const W = inboxRow({ node_id: "PR_W", number: 13, title: "Waiting on reviewers", bucket: "WAITING", repo_full_name: "acme/web" });

let apiRef: ReturnType<typeof mockApi>;

async function ready(setup: (api: ReturnType<typeof mockApi>) => void = () => {}) {
  const api = mockApi();
  apiRef = api;
  setup(api);
  api.inbox = { rows: { NeedsMe: [A, B], Pinned: [], Waiting: [W], Done: [] }, tally: { needs_me: 2, pinned: 0, waiting: 1, done: 0, snoozed: 0 } };
  render(App, { api });
  await waitFor(() => expect(screen.queryByTestId("inbox-loading")).toBeNull());
  await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
}

const ctrlK = () => fireEvent.keyDown(window, { key: "k", ctrlKey: true });

describe("U30: command palette in the app", () => {
  it("clause 1: Ctrl+K shows the palette", async () => {
    await ready();
    expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull();
    await ctrlK();
    expect(await screen.findByRole("dialog", { name: "Command palette" })).toBeTruthy();
    const list = screen.getByTestId("palette-list");
    expect(within(list).getAllByRole("option")).toHaveLength(3);
  });

  it("clause 2: Enter on a PR row selects that PR in the inbox", async () => {
    await ready();
    await ctrlK();
    const input = await screen.findByTestId("palette-input");
    await fireEvent.input(input, { target: { value: "billing" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull());
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.id).toBe("PR_B"));
    const selected = screen.getAllByRole("option").filter((o) => o.getAttribute("aria-selected") === "true");
    expect(selected.map((o) => o.textContent).join(" ")).toContain("Add billing page");
  });

  it("clause 3: Esc closes it", async () => {
    await ready();
    await ctrlK();
    const input = await screen.findByTestId("palette-input");
    await fireEvent.keyDown(input, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull());
    expect(screen.getByTestId("detail-slot").dataset.id).toBe("");
  });

  it("action mode: '>' + Enter runs an inbox action on the selected PR", async () => {
    await ready();
    await ctrlK();
    const input = await screen.findByTestId("palette-input");
    await fireEvent.input(input, { target: { value: "billing" } });
    await fireEvent.input(input, { target: { value: ">done" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(apiRef.calls.markDone).toEqual(["PR_B"]));
  });
});

describe("keymap help wiring: help overlay in the app", () => {
  it("? shows KeymapHelp listing the registered bindings", async () => {
    await ready();
    expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).toBeNull();
    await fireEvent.keyDown(window, { key: "?", shiftKey: true });
    const dialog = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    const ids = within(dialog).getAllByRole("listitem").map((li) => li.getAttribute("data-binding"));
    expect(ids).toContain("palette.open");
    expect(ids).toContain("help.open");
  });

  it("Esc closes it", async () => {
    await ready();
    await fireEvent.keyDown(window, { key: "?", shiftKey: true });
    await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    await fireEvent.keyDown(document.activeElement ?? window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Keyboard shortcuts" })).toBeNull());
  });
});

describe("keymap help wiring: navigation keys in the app", () => {
  const press = (key: string, init: KeyboardEventInit = {}) => fireEvent.keyDown(window, { key, ...init });

  it("g w opens the Waiting view", async () => {
    await ready();
    await press("g");
    await press("w");
    await waitFor(() => expect(screen.getByRole("link", { name: /Waiting/ }).getAttribute("aria-current")).toBe("page"));
  });

  it("] and [ cycle the inbox tabs", async () => {
    await ready();
    await press("]");
    await waitFor(() => expect(screen.getByRole("link", { name: /Pinned/ }).getAttribute("aria-current")).toBe("page"));
    await press("[");
    await waitFor(() => expect(screen.getByRole("link", { name: /Pinned/ }).getAttribute("aria-current")).toBeNull());
  });

  it("r opens the review view for the selected PR; list keys rest until Esc", async () => {
    await ready();
    await press("r");
    expect(screen.queryByTestId("review-view")).toBeNull();
    await fireEvent.click(screen.getAllByRole("option")[0]);
    await press("r");
    await screen.findByTestId("review-uncloned");
    await press("w");
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    await fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("review-view")).toBeNull());
    await fireEvent.click(await screen.findByTestId("detail-review"));
    await screen.findByTestId("review-view");
  });

  it("Ctrl+Z undoes the last disposition", async () => {
    const calls: unknown[] = [];
    await ready();
    const undo = apiRef.undo.bind(apiRef);
    apiRef.undo = async (t) => (calls.push(t), undo(t));
    await fireEvent.click(screen.getAllByRole("option")[0]);
    await fireEvent.click(await screen.findByTestId("mark-done"));
    await screen.findByTestId("undo-toast");
    await press("z", { ctrlKey: true });
    await waitFor(() => expect(calls).toHaveLength(1));
  });

  it("the help overlay lists only keys that do something", async () => {
    await ready();
    await press("?", { shiftKey: true });
    const dialog = await screen.findByRole("dialog", { name: "Keyboard shortcuts" });
    const ids = within(dialog).getAllByRole("listitem").map((li) => li.getAttribute("data-binding"));
    expect(ids).toEqual(expect.arrayContaining(["go.waiting", "tab.next", "tab.prev", "disposition.undo"]));
    // The inbox wires done, snooze, pin, open and worktree; x (multi-select) is not wired.
    expect(ids).toEqual(expect.arrayContaining(["row.done", "row.snooze", "row.pin", "row.open", "row.wait", "row.review"]));
    expect(ids).not.toContain("row.select");
    expect(ids).toContain("go.workspace.1");
  });
});

describe("workspaces crud wiring: the Workspaces view in the app", () => {
  async function openWorkspaces(seed: { id: number; name: string }[] = []) {
    await ready();
    apiRef.workspaces = seed;
    await fireEvent.keyDown(window, { key: "g" });
    await fireEvent.keyDown(window, { key: "i" });
    await fireEvent.click(screen.getByRole("button", { name: /Workspaces/ }));
    await screen.findByRole("heading", { name: "Workspaces" });
  }

  it("creating a workspace calls create_workspace and lists it", async () => {
    await openWorkspaces();
    await fireEvent.input(screen.getByLabelText("New workspace"), { target: { value: "Api" } });
    await fireEvent.click(screen.getByRole("button", { name: "Create" }));
    await waitFor(() => expect(apiRef.createWorkspaceCalls).toEqual(["Api"]));
    expect(await screen.findByRole("button", { name: "Api" })).toBeTruthy();
    expect(apiRef.workspaces.map((w) => w.name)).toEqual(["Api"]);
  });

  it("renaming a workspace calls rename_workspace", async () => {
    await openWorkspaces([{ id: 7, name: "Api" }]);
    await fireEvent.click(await screen.findByRole("button", { name: "Rename" }));
    await fireEvent.input(screen.getByLabelText("Rename Api"), { target: { value: "Core" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save name" }));
    await waitFor(() => expect(apiRef.renameWorkspaceCalls).toEqual([[7, "Core"]]));
    expect(await screen.findByRole("button", { name: "Core" })).toBeTruthy();
  });

  it("deleting a workspace asks to confirm, then calls delete_workspace", async () => {
    await openWorkspaces([{ id: 7, name: "Api" }]);
    await fireEvent.click(await screen.findByRole("button", { name: "Delete" }));
    expect(apiRef.deleteWorkspaceCalls).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Confirm delete" }));
    await waitFor(() => expect(apiRef.deleteWorkspaceCalls).toEqual([7]));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Api" })).toBeNull());
  });

  it("a refused name shows plain text and lists nothing", async () => {
    await openWorkspaces();
    apiRef.createWorkspace = async () => ({ error: "InvalidName" });
    await fireEvent.input(screen.getByLabelText("New workspace"), { target: { value: "Api" } });
    await fireEvent.click(screen.getByRole("button", { name: "Create" }));
    expect((await screen.findByRole("alert")).textContent).toContain("already used");
    expect(screen.queryByRole("button", { name: "Api" })).toBeNull();
  });
});

describe("workspace keys wiring: g 1-9 in the app", () => {
  async function withWorkspaces() {
    A.repo_id = 1;
    B.repo_id = 2;
    await ready();
    apiRef.workspaces = [{ id: 7, name: "Frontend" }, { id: 8, name: "Backend" }];
    apiRef.workspaceReposById = {
      7: [{ repo_id: 1, full_name: "acme/web", muted: false }],
      8: [{ repo_id: 2, full_name: "acme/api", muted: false }],
    };
    await fireEvent.keyDown(window, { key: "g" });
    await fireEvent.keyDown(window, { key: "i" });
    await fireEvent.click(screen.getByRole("button", { name: /Workspaces/ }));
    await screen.findByRole("heading", { name: "Workspaces" });
    await waitFor(() => expect(screen.getAllByTestId("sidebar-workspace")).toHaveLength(2));
    await fireEvent.keyDown(window, { key: "g" });
    await fireEvent.keyDown(window, { key: "i" });
    await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
  }
  const keyG = async (d: string) => {
    await fireEvent.keyDown(window, { key: "g" });
    await fireEvent.keyDown(window, { key: d });
  };
  const rows = () => screen.queryAllByRole("option").map((o) => o.textContent ?? "");

  it("g 1 selects the first workspace and scopes the inbox to its repos", async () => {
    await withWorkspaces();
    await keyG("1");
    await waitFor(() => expect(apiRef.calls.listWorkspaceRepos).toContain(7));
    await waitFor(() => expect(rows().join(" ")).toContain("Fix login redirect"));
    expect(rows().join(" ")).not.toContain("Add billing page");
  });

  it("a workspace that gains a repo shows its PRs once the inbox is shown again", async () => {
    await withWorkspaces();
    await keyG("1");
    await waitFor(() => expect(rows().join(" ")).not.toContain("Add billing page"));
    apiRef.workspaceReposById![7] = [
      { repo_id: 1, full_name: "acme/web", muted: false },
      { repo_id: 2, full_name: "acme/api", muted: false },
    ];
    await fireEvent.click(screen.getByRole("button", { name: /Workspaces/ }));
    await screen.findByRole("heading", { name: "Workspaces" });
    await keyG("i");
    await waitFor(() => expect(rows().join(" ")).toContain("Add billing page"));
  });

  it("g 2 selects the second workspace", async () => {
    await withWorkspaces();
    await keyG("2");
    await waitFor(() => expect(apiRef.calls.listWorkspaceRepos).toContain(8));
    await waitFor(() => expect(rows().join(" ")).toContain("Add billing page"));
    expect(rows().join(" ")).not.toContain("Fix login redirect");
  });

  it("g 9 with fewer than nine workspaces does nothing", async () => {
    await withWorkspaces();
    const before = apiRef.calls.listWorkspaceRepos.length;
    await keyG("9");
    expect(apiRef.calls.listWorkspaceRepos.length).toBe(before);
    expect(rows().join(" ")).toContain("Add billing page");
    expect(rows().join(" ")).toContain("Fix login redirect");
  });
});

describe("Open in Claude wiring", () => {
  it("the detail finds the repo's checkout through the app's own api", async () => {
    await ready((api) => {
      api.getPrDetailImpl = async () => ({ ok: prDetail({ summary: prSummary({ node_id: "PR_B", repo_full_name: "acme/api", number: 12 }) }) });
      api.repos = [{ repo_id: 1, org: "acme", name: "api", full_name: "acme/api", default_branch: "main", is_archived: false, local_path: "/home/tom/code/acme/api", clone_target: "/home/tom/code/acme/api", open_prs: 1 } as never];
    });
    await ctrlK();
    const input = await screen.findByTestId("palette-input");
    await fireEvent.input(input, { target: { value: "billing" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.id).toBe("PR_B"));
    const line = await screen.findByTestId("claude-folder");
    await waitFor(() => expect(line.textContent).toContain("/home/tom/code/acme/api"));
  });
});
