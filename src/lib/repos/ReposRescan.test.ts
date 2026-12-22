// The Repos view matches the folders on disk to its repos: on open, on a click, and when the window is focused again.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { RepoInfo_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { cloneFailures } from "./failures";
import Repos from "./Repos.svelte";
import { describeScan } from "./scanNote";

const repo = (id: number, name: string, local: string | null = null): RepoInfo_Serialize => ({
  repo_id: id, org: "acme", name, full_name: `acme/${name}`, default_branch: "main", is_archived: false,
  local_path: local, clone_target: `/code/acme/${name}`, open_prs: 0, pushed_at: null, contributed: false,
});

/** Waits until the opening scan has finished (the button is enabled again). */
const idle = () => waitFor(() => expect(screen.getByTestId("repos-rescan").hasAttribute("disabled")).toBe(false));

beforeEach(() => {
  localStorage.clear();
  cloneFailures.set({});
});
afterEach(() => cleanup());

describe("rescanning folders", () => {
  it("opening the view scans, and a clone found on disk shows as cloned", async () => {
    const api = mockApi();
    api.repos = [repo(1, "api"), repo(2, "web")];
    const rescan = vi.fn(async () => {
      api.repos = [repo(1, "api", "/code/acme/api"), repo(2, "web")];
      return { matched: 1, unmatched: 1 };
    });
    render(Repos, { api, rescan });
    await waitFor(() => expect(rescan).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.getByTestId("repos-count").textContent).toContain("1 of 2 cloned"));
  });

  it("the Rescan folders button scans again and picks up a deleted clone", async () => {
    const api = mockApi();
    api.repos = [repo(1, "api", "/code/acme/api")];
    const rescan = vi.fn(async () => {
      if (rescan.mock.calls.length > 1) api.repos = [repo(1, "api")];
    });
    render(Repos, { api, rescan });
    await waitFor(() => expect(screen.getByTestId("repos-count").textContent).toContain("1 of 1 cloned"));
    await idle();
    await fireEvent.click(screen.getByTestId("repos-rescan"));
    await waitFor(() => expect(screen.getByTestId("repos-count").textContent).toContain("0 of 1 cloned"));
    expect(rescan).toHaveBeenCalledTimes(2);
  });

  it("coming back to the window scans, but not more than every 30 seconds", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      const api = mockApi();
      api.repos = [repo(1, "api")];
      const rescan = vi.fn(async () => {});
      render(Repos, { api, rescan });
      await waitFor(() => expect(rescan).toHaveBeenCalledTimes(1));
      await idle();
      window.dispatchEvent(new Event("focus"));
      await Promise.resolve();
      expect(rescan).toHaveBeenCalledTimes(1);
      vi.setSystemTime(Date.now() + 31_000);
      window.dispatchEvent(new Event("focus"));
      await waitFor(() => expect(rescan).toHaveBeenCalledTimes(2));
    } finally {
      vi.useRealTimers();
    }
  });

  it("a manual scan says where it looked and how many repos it found", async () => {
    const api = mockApi();
    api.repos = [repo(1, "api"), repo(2, "web")];
    const rescan = vi.fn(async () => ({ matched: 1, unmatched: 1 }));
    render(Repos, { api, rescan });
    await idle();
    expect(screen.queryByTestId("repos-scan-note")).toBeNull();
    await fireEvent.click(screen.getByTestId("repos-rescan"));
    await waitFor(() => expect(screen.getByTestId("repos-scan-note").textContent).toContain("Looked in /code and your clone folders"));
  });

  it("the note names what could have been missed", () => {
    const base = { matched: 0, unmatched: 5, git_folders: 4, unreadable: 0, first_error: null, not_listed: [], other_remotes: [], skipped_dirs: [] };
    expect(describeScan(base, "/code", 5)).toBe("Looked in /code and your clone folders: 4 git folders found, 0 of 5 repos matched.");
    const t = describeScan({ ...base, unreadable: 2, first_error: "detected dubious ownership", not_listed: ["a/b"], other_remotes: ["https://git.example.com/x/y.git"], skipped_dirs: ["work", "tmp"] }, "/code", 5);
    expect(t).toContain("Folders not entered (not the name of an enabled org): work, tmp.");
    expect(t).toContain("2 could not be read (git said: detected dubious ownership).");
    expect(t).toContain("On disk but not in this list: a/b. Is their org enabled?");
    expect(t).toContain("Remotes that are not GitHub: https://git.example.com/x/y.git.");
    expect(describeScan(undefined, "/code", 5)).toBe("Looked in /code and your clone folders.");
  });

  it("a failing scan leaves the list as it was", async () => {
    const api = mockApi();
    api.repos = [repo(1, "api", "/code/acme/api")];
    const rescan = vi.fn(async () => {
      throw new Error("scan failed");
    });
    render(Repos, { api, rescan });
    await waitFor(() => expect(rescan).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByTestId("repos-rescan").hasAttribute("disabled")).toBe(false));
    expect(screen.getByTestId("repos-count").textContent).toContain("1 of 1 cloned");
  });

  it("without a scanner there is no button and the list still loads", async () => {
    const api = mockApi();
    api.repos = [repo(1, "api")];
    render(Repos, { api });
    await waitFor(() => expect(screen.getByTestId("repos-count").textContent).toContain("0 of 1"));
    expect(screen.queryByTestId("repos-rescan")).toBeNull();
  });
});
