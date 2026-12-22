// U57: a snoozed PR can be brought back, and failed org lookups are named.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { mockApi } from "../shell/mockApi";
import { isPrList } from "../shell/view";
import Repos from "../repos/Repos.svelte";
import DispositionActions from "./DispositionActions.svelte";
import { inboxRow } from "./fixtures";

const row = (disposition: string) => inboxRow({ node_id: "PR_1", disposition });

describe("snoozed PRs (U57)", () => {
  it("Snoozed is a list of its own", () => {
    expect(isPrList("Snoozed")).toBe(true);
  });

  it("offers Unsnooze only on a snoozed PR, and calls it", async () => {
    const api = mockApi();
    const { unmount } = render(DispositionActions, { props: { row: row("INBOX"), api } });
    expect(screen.queryByTestId("unsnooze")).toBeNull();
    unmount();
    render(DispositionActions, { props: { row: row("SNOOZED"), api } });
    await fireEvent.click(screen.getByTestId("unsnooze"));
    await waitFor(() => expect(api.calls.unsnooze).toEqual(["PR_1"]));
  });
});

describe("account errors (U57)", () => {
  it("Repos names the account whose orgs could not be read", async () => {
    const api = mockApi();
    api.repos = [{ repo_id: 1, org: "acme", name: "api", full_name: "acme/api", default_branch: "main", is_archived: false, local_path: null, clone_target: "/c/acme/api", open_prs: 0, pushed_at: null, contributed: false }];
    render(Repos, { api, accounts: [{ login: "work", active: false, enabled: true, signed_in: true, orgs: [], error: "Forbidden" }] });
    const note = await screen.findByTestId("account-failed");
    expect(note.textContent).toContain("work's orgs could not be read");
    expect(note.textContent).toContain("(Forbidden)");
  });
});
