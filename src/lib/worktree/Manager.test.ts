// U28: the Worktree Manager lists every recorded worktree; removing one needs
// confirmation and a clean-status check.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import Manager from "./Manager.svelte";

const worktrees = [
  { id: 1, path: "/home/tom/worktrees/api/pr-1", branch: "octoloco/pr-1", head_sha: "aaa" },
  { id: 2, path: "/home/tom/worktrees/api/pr-2", branch: "octoloco/pr-2", head_sha: "bbb" },
  { id: 3, path: "/home/tom/worktrees/web/pr-3", branch: "octoloco/pr-3", head_sha: "ccc" },
];

function setup(clean = true) {
  const removed: string[] = [];
  const checked: string[] = [];
  render(Manager, {
    worktrees,
    isClean: async (path: string) => {
      checked.push(path);
      return clean;
    },
    onremove: async (path: string) => {
      removed.push(path);
    },
  });
  return { removed, checked };
}

describe("U28: Worktree Manager", () => {
  it("lists every recorded worktree", () => {
    setup();
    const rows = screen.getAllByTestId("worktree-row");
    expect(rows).toHaveLength(3);
    expect(rows[0].textContent).toContain("/home/tom/worktrees/api/pr-1");
    expect(rows[2].textContent).toContain("octoloco/pr-3");
  });

  it("removing needs confirmation: the first click removes nothing", async () => {
    const { removed, checked } = setup();
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[1]);
    expect(screen.getByRole("alert").textContent).toContain("/home/tom/worktrees/api/pr-2");
    expect(removed).toEqual([]);
    expect(checked).toEqual([]);
  });

  it("confirming runs the dirty check, then removes a clean worktree", async () => {
    const { removed, checked } = setup(true);
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[1]);
    await fireEvent.click(screen.getByRole("button", { name: "Confirm remove" }));
    await waitFor(() => expect(removed).toEqual(["/home/tom/worktrees/api/pr-2"]));
    expect(checked).toEqual(["/home/tom/worktrees/api/pr-2"]);
  });

  it("a dirty worktree is not removed even after confirmation", async () => {
    const { removed } = setup(false);
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[0]);
    await fireEvent.click(screen.getByRole("button", { name: "Confirm remove" }));
    await waitFor(() => expect(screen.getByRole("status").textContent).toContain("uncommitted changes"));
    expect(removed).toEqual([]);
  });
});

describe("Worktrees view: root-relative paths and filter", () => {
  it("shows paths relative to the code root, with the full path as the tooltip", () => {
    render(Manager, { worktrees, root: "/home/tom/worktrees", isClean: async () => true, onremove: async () => {} });
    const code = screen.getAllByTestId("worktree-row")[0].querySelector("code")!;
    expect(code.textContent).toBe("api/pr-1");
    expect(code.getAttribute("title")).toBe("/home/tom/worktrees/api/pr-1");
  });
  it("understands a root written with ~", () => {
    render(Manager, { worktrees, root: "~/worktrees", isClean: async () => true, onremove: async () => {} });
    expect(screen.getAllByTestId("worktree-row")[1].querySelector("code")!.textContent).toBe("api/pr-2");
  });
  it("filters by path or branch", async () => {
    render(Manager, { worktrees, isClean: async () => true, onremove: async () => {} });
    await fireEvent.input(screen.getByLabelText("Filter worktrees"), { target: { value: "web" } });
    expect(screen.getAllByTestId("worktree-row")).toHaveLength(1);
    await fireEvent.input(screen.getByLabelText("Filter worktrees"), { target: { value: "zzz" } });
    expect(screen.queryAllByTestId("worktree-row")).toHaveLength(0);
  });
});

describe("W6: clean up worktrees of merged or closed PRs", () => {
  const mixed = [
    { id: 1, path: "/w/pr-1", branch: "octoloco/pr-1", head_sha: "a", pr_closed: true },
    { id: 2, path: "/w/pr-2", branch: "octoloco/pr-2", head_sha: "b", pr_closed: true },
    { id: 3, path: "/w/pr-3", branch: "octoloco/pr-3", head_sha: "c", pr_closed: false },
  ];
  function run(dirty: string[] = []) {
    const removed: string[] = [];
    render(Manager, {
      worktrees: mixed,
      isClean: async (p: string) => !dirty.includes(p),
      onremove: async (p: string) => {
        removed.push(p);
      },
    });
    return removed;
  }

  it("offers cleanup only for closed ones and asks before removing", async () => {
    const removed = run();
    expect(screen.getByTestId("worktree-cleanup").textContent).toContain("2 worktrees belong to merged or closed PRs");
    await fireEvent.click(screen.getByTestId("worktree-cleanup-ask"));
    expect(removed).toEqual([]);
    await fireEvent.click(screen.getByTestId("worktree-cleanup-confirm"));
    await waitFor(() => expect(removed).toEqual(["/w/pr-1", "/w/pr-2"]));
    expect(screen.getByRole("status").textContent).toContain("Removed 2 worktrees.");
  });

  it("keeps a closed PR's worktree that has uncommitted changes", async () => {
    const removed = run(["/w/pr-1"]);
    await fireEvent.click(screen.getByTestId("worktree-cleanup-ask"));
    await fireEvent.click(screen.getByTestId("worktree-cleanup-confirm"));
    await waitFor(() => expect(removed).toEqual(["/w/pr-2"]));
    await waitFor(() => expect(screen.getByRole("status").textContent).toContain("Kept 1"));
  });

  it("shows no cleanup offer when no PR is closed", () => {
    setup();
    expect(screen.queryByTestId("worktree-cleanup")).toBeNull();
  });
});

describe("the refreshed worktree rows", () => {
  const wts = [
    { id: 1, path: "/home/me/code/acme/api.worktrees/pr-1", branch: "feat/a", head_sha: "a".repeat(40), pr_closed: true },
    { id: 2, path: "/home/me/code/acme/api.worktrees/pr-2", branch: "feat/b", head_sha: "b".repeat(40) },
  ];

  it("shows a pill only on a row whose PR is merged or closed", () => {
    render(Manager, { worktrees: wts, isClean: async () => true, onremove: async () => {} });
    const rows = screen.getAllByTestId("worktree-row");
    expect(within(rows[0]).getByTestId("worktree-closed").textContent).toBe("PR merged or closed");
    expect(within(rows[1]).queryByTestId("worktree-closed")).toBeNull();
  });

  it("offers Editor and Terminal only when launching is wired, and passes the row's path", async () => {
    const onlaunch = vi.fn();
    const { unmount } = render(Manager, { worktrees: wts, isClean: async () => true, onremove: async () => {} });
    expect(screen.queryByTestId("worktree-editor")).toBeNull();
    unmount();
    render(Manager, { worktrees: wts, isClean: async () => true, onremove: async () => {}, onlaunch });
    const row = screen.getAllByTestId("worktree-row")[1];
    await fireEvent.click(within(row).getByTestId("worktree-editor"));
    await fireEvent.click(within(row).getByTestId("worktree-terminal"));
    expect(onlaunch.mock.calls).toEqual([
      [wts[1].path, "editor"],
      [wts[1].path, "terminal"],
    ]);
  });
});
