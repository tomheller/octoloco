// U30: Cmd or Ctrl K opens the palette; typing filters PRs; Enter opens one.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createKeymap, type Keymap, type Platform } from "../keyboard/keymap";
import { inboxRow } from "../inbox/fixtures";
import Palette from "./Palette.svelte";

const rows = [
  inboxRow({ node_id: "PR_1", number: 1, title: "Fix login redirect", repo_full_name: "acme/web" }),
  inboxRow({ node_id: "PR_2", number: 2, title: "Add billing page", repo_full_name: "acme/api" }),
  inboxRow({ node_id: "PR_3", number: 3, title: "Fix billing typo", repo_full_name: "acme/docs" }),
];

let km: Keymap | null = null;
afterEach(() => km?.dispose());

function setup(platform: Platform = "other") {
  km = createKeymap({ platform });
  km.attach(document);
  const onopen = vi.fn();
  const run = vi.fn();
  render(Palette, { rows, keymap: km, onopen, actions: [{ id: "done", label: "Mark done", run }] });
  return { onopen, run };
}

const press = (key: string, init: KeyboardEventInit = {}) =>
  document.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));

describe("U30: command palette", () => {
  it("Ctrl K opens it on other platforms, Cmd K on mac", async () => {
    setup("other");
    expect(screen.queryByRole("dialog")).toBeNull();
    press("k", { ctrlKey: true });
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });

  it("Cmd K opens it on mac", async () => {
    setup("mac");
    press("k", { ctrlKey: true });
    expect(screen.queryByRole("dialog")).toBeNull();
    press("k", { metaKey: true });
    expect(await screen.findByRole("dialog")).toBeTruthy();
  });

  it("typing filters PRs", async () => {
    setup();
    press("k", { ctrlKey: true });
    const input = await screen.findByTestId("palette-input");
    expect(screen.getAllByRole("option")).toHaveLength(3);
    await fireEvent.input(input, { target: { value: "billing" } });
    expect(screen.getAllByRole("option").map((o) => o.getAttribute("data-node"))).toEqual(["PR_2", "PR_3"]);
    await fireEvent.input(input, { target: { value: "fix billing" } });
    expect(screen.getAllByRole("option").map((o) => o.getAttribute("data-node"))).toEqual(["PR_3"]);
    await fireEvent.input(input, { target: { value: "zzz" } });
    expect(screen.getByTestId("palette-empty")).toBeTruthy();
  });

  it("Enter opens the selected PR and closes the palette", async () => {
    const { onopen } = setup();
    press("k", { ctrlKey: true });
    const input = await screen.findByTestId("palette-input");
    await fireEvent.input(input, { target: { value: "billing" } });
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(onopen).toHaveBeenCalledTimes(1);
    expect(onopen.mock.calls[0][0].node_id).toBe("PR_3");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("> switches to actions, Enter runs the action on the selected PR", async () => {
    const { run, onopen } = setup();
    press("k", { ctrlKey: true });
    const input = await screen.findByTestId("palette-input");
    await fireEvent.input(input, { target: { value: ">done" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(run).toHaveBeenCalledTimes(1);
    expect(run.mock.calls[0][0].node_id).toBe("PR_1");
    expect(onopen).not.toHaveBeenCalled();
  });

  it("> runs the action on the PR the cursor is on in the filtered list", async () => {
    const { run, onopen } = setup();
    press("k", { ctrlKey: true });
    const input = await screen.findByTestId("palette-input");
    await fireEvent.input(input, { target: { value: "billing" } });
    await fireEvent.keyDown(input, { key: "ArrowDown" });
    await fireEvent.input(input, { target: { value: ">done" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(run).toHaveBeenCalledTimes(1);
    expect(run.mock.calls[0][0].node_id).toBe("PR_3");
    expect(onopen).not.toHaveBeenCalled();
  });

  it("Escape closes it", async () => {
    setup();
    press("k", { ctrlKey: true });
    await screen.findByRole("dialog");
    press("Escape");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});

describe("U39: palette filters", () => {
  const prs = [
    inboxRow({ node_id: "PR_1", number: 1, title: "One", repo_full_name: "acme/api", author_login: "jordan-dev" }),
    inboxRow({ node_id: "PR_2", number: 2, title: "Two", repo_full_name: "acme/web", author_login: "sam" }),
    { ...inboxRow({ node_id: "PR_3", number: 3, title: "Three", repo_full_name: "globex/api", author_login: "sam" }), labels: ["bug"] },
  ];
  async function type(value: string) {
    const k = createKeymap({ platform: "other" });
    k.attach(document);
    km = k;
    render(Palette, { rows: prs, keymap: k });
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true, cancelable: true }));
    await fireEvent.input(await screen.findByTestId("palette-input"), { target: { value } });
    return screen.queryAllByRole("option").map((o) => o.getAttribute("data-node"));
  }

  it("palette filter repo: lists only that repo's PRs", async () => {
    expect(await type("repo:acme/api")).toEqual(["PR_1"]);
  });
  it("palette filter author: lists only that author's PRs", async () => {
    expect(await type("author:jordan-dev")).toEqual(["PR_1"]);
  });
  it("palette filter org: lists only that org's PRs", async () => {
    expect(await type("org:acme")).toEqual(["PR_1", "PR_2"]);
  });
  it("palette filter label: lists only PRs with that label", async () => {
    expect(await type("label:bug")).toEqual(["PR_3"]);
  });
});
