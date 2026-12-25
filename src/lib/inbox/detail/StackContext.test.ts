// U22: stack context in the detail pane, from cached branch data only.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { PrSummary_Serialize } from "../../bindings";
import StackContext from "./StackContext.svelte";

function pr(over: Partial<PrSummary_Serialize>): PrSummary_Serialize {
  return {
    node_id: "PR_X", repo_full_name: "acme/app", number: 1, title: "T", body: null,
    url: "https://github.com/acme/app/pull/1", author_login: "octo", state: "OPEN",
    is_draft: false, head_ref: null, head_sha: null, base_ref: "main", is_fork: false, own: false, staged: 0,
    review_decision: null, mergeable: null, ci_state: null,
    created_at: "2026-11-18T10:00:00Z", ["remote_updated_at"]: "2026-11-18T10:00:00Z",
    labels: [], participants: [], ...over,
  };
}

const MID = pr({ node_id: "PR_M", number: 2, title: "Middle", head_ref: "feat-b", base_ref: "feat-a" });
const PARENT = pr({ node_id: "PR_P", number: 1, title: "Parent PR", head_ref: "feat-a", base_ref: "main", ci_state: "SUCCESS" });
const CHILD = pr({ node_id: "PR_C", number: 3, title: "Child PR", head_ref: "feat-c", base_ref: "feat-b", state: "MERGED" });

describe("StackContext", () => {
  it("puts nothing on a fork's branch", () => {
    render(StackContext, { pr: MID, cached: [{ ...PARENT, is_fork: true }] });
    expect(screen.queryByText(/Parent PR/)).toBeNull();
  });

  it("shows the related parent and child PRs with their status", () => {
    render(StackContext, { pr: MID, cached: [MID, PARENT, CHILD] });
    expect(screen.getByText(/Parent PR/)).toBeTruthy();
    expect(screen.getByText(/Child PR/)).toBeTruthy();
    expect(screen.getByTestId("stack-status-1").textContent).toBe("OPEN · CI SUCCESS");
    expect(screen.getByTestId("stack-status-3").textContent).toBe("MERGED");
  });

  it("selecting a related PR opens it in the existing pane", async () => {
    const onopen = vi.fn();
    render(StackContext, { pr: MID, cached: [MID, PARENT, CHILD], onopen });
    await fireEvent.click(screen.getByRole("button", { name: /Parent PR/ }));
    expect(onopen).toHaveBeenCalledWith("PR_P");
  });

  it("renders no stack section when no relationship is known", () => {
    const stranger = pr({ node_id: "PR_S", number: 9, head_ref: "other", base_ref: "main" });
    render(StackContext, { pr: MID, cached: [MID, stranger] });
    expect(screen.queryByLabelText("Stack")).toBeNull();
  });

  it("ignores same-named branches in other repos", () => {
    const foreign = pr({ node_id: "PR_F", number: 7, repo_full_name: "other/repo", head_ref: "feat-a" });
    render(StackContext, { pr: MID, cached: [MID, foreign] });
    expect(screen.queryByLabelText("Stack")).toBeNull();
  });
});
