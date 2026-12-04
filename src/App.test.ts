// U16, U30: the command palette is mounted in the app on Cmd/Ctrl+K.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "./App.svelte";
import { inboxRow } from "./lib/inbox/fixtures";
import { mockApi } from "./lib/shell/mockApi";

const A = inboxRow({ node_id: "PR_A", number: 11, title: "Fix login redirect", repo_full_name: "acme/web" });
const B = inboxRow({ node_id: "PR_B", number: 12, title: "Add billing page", repo_full_name: "acme/api" });
const W = inboxRow({ node_id: "PR_W", number: 13, title: "Waiting on reviewers", bucket: "WAITING", repo_full_name: "acme/web" });

let apiRef: ReturnType<typeof mockApi>;

async function ready() {
  const api = mockApi();
  apiRef = api;
  api.inbox = { rows: { NeedsMe: [A, B], Pinned: [], Waiting: [W], Done: [] }, tally: { needs_me: 2, pinned: 0, waiting: 1, done: 0 } };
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
    // row.wait (w: open in worktree) is wired deliberately; the other row keys are not.
    expect(ids).toContain("row.wait");
    expect(ids.some((id) => (id?.startsWith("row.") && id !== "row.wait") || id?.startsWith("go.workspace."))).toBe(false);
  });
});
