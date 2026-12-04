// W10: unmapped repositories offer Locate clone and a gh repo clone helper.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import LocateClone from "./LocateClone.svelte";

function setup(localPath: string | null = null, picked: string | null = "/home/tom/src/web") {
  const saved: Array<[number, string]> = [];
  render(LocateClone, {
    repoId: 7,
    repoFullName: "acme/web",
    localPath,
    setRepoLocalPath: async (id: number, p: string) => {
      saved.push([id, p]);
      return null;
    },
    pickDirectory: async () => picked,
  });
  return { saved };
}

describe("W10: Locate clone", () => {
  it("clause 1: a repo with no local_path has the worktree action disabled with a reason", () => {
    setup();
    expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByTestId("worktree-reason").textContent).toContain("acme/web has no local clone");
  });

  it("a mapped repo has the action enabled and no banner", () => {
    setup("/home/tom/src/web");
    expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(false);
    expect(screen.queryByTestId("clone-banner")).toBeNull();
  });

  it("clause 2: Locate clone sets the path through set_repo_local_path", async () => {
    const { saved } = setup();
    await fireEvent.click(screen.getByRole("button", { name: "Locate clone" }));
    await waitFor(() => expect(saved).toEqual([[7, "/home/tom/src/web"]]));
    await waitFor(() => expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(false));
  });

  it("a cancelled picker saves nothing", async () => {
    const { saved } = setup(null, null);
    await fireEvent.click(screen.getByRole("button", { name: "Locate clone" }));
    await Promise.resolve();
    expect(saved).toEqual([]);
    expect((screen.getByTestId("worktree-action") as HTMLButtonElement).disabled).toBe(true);
  });

  it("clause 3: the banner shows the gh repo clone command for that repo", () => {
    setup();
    expect(screen.getByTestId("clone-command").textContent).toBe("gh repo clone acme/web");
  });
});
