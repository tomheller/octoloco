// U56: a "show" choice that matches nothing says so once.
import { render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import { mockApi } from "../shell/mockApi";
import Repos from "./Repos.svelte";

afterEach(() => localStorage.clear());

describe("Repos with nothing to show (U56)", () => {
  it("says once that nothing matches, without empty quotes", async () => {
    localStorage.setItem("octoloco.repos.show", "contributed");
    const api = mockApi();
    api.repos = [{ repo_id: 1, org: "acme", name: "api", full_name: "acme/api", default_branch: "main", is_archived: false, local_path: null, clone_target: "/c/acme/api", open_prs: 0, pushed_at: null, contributed: false }];
    render(Repos, { api });
    const note = await screen.findByTestId("repos-no-match");
    expect(note.textContent).toContain("No repo matches.");
    expect(note.textContent).not.toContain('""');
    expect(screen.getAllByText(/No repo matches/)).toHaveLength(1);
  });
});
