// U9 part 4, U12 (item 119): the detail pane's Checks section lists check
// runs failing first, opens each through the opener only, and says so when
// there are none.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { CheckRun_Serialize } from "../../bindings";
import { createViewedStore } from "../../stores/viewed";
import InboxDetail from "../InboxDetail.svelte";
import { inboxRow, prDetail, prSummary } from "../fixtures";
import Checks from "./Checks.svelte";
import { checkGroup, checkGroups, checkUrl, checkWord } from "./checks";

const PR_URL = "https://github.com/acme/api/pull/42";
const HEAD = "c".repeat(40);
const OLD = "d".repeat(40);

function run(id: string, name: string, status: string | null, conclusion: string | null, over: Partial<CheckRun_Serialize> = {}): CheckRun_Serialize {
  return {
    id,
    head_sha: HEAD,
    name,
    status,
    conclusion,
    is_required: null,
    details_url: `https://github.com/acme/api/runs/${id}`,
    completed_at: null,
    ...over,
  };
}

const RUNS: CheckRun_Serialize[] = [
  run("K1", "lint", "COMPLETED", "SUCCESS"),
  run("K2", "unit", "COMPLETED", "FAILURE", { is_required: true }),
  run("K3", "e2e", "IN_PROGRESS", null),
  run("K4", "build", "COMPLETED", "TIMED_OUT"),
  run("K5", "docs", "COMPLETED", "SKIPPED", { details_url: null }),
  run("K6", "unit", "COMPLETED", "SUCCESS", { head_sha: OLD }),
];

async function pane(check_runs: CheckRun_Serialize[] = RUNS, open = vi.fn(async () => true)) {
  const d = prDetail({ check_runs, summary: prSummary({ url: PR_URL, head_sha: HEAD }) });
  const load = vi.fn(async () => ({ ok: d }));
  render(InboxDetail, { row: inboxRow({ node_id: "PR_D" }), viewed: createViewedStore({ now: () => 0 }), load, open });
  await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
  await fireEvent.click(screen.getByRole("tab", { name: /Checks/ }));
  return { open };
}

afterEach(() => vi.restoreAllMocks());

// --- clause 1: name, status, conclusion; failing first ---
describe("U9 clause 1 (item 119): Checks lists runs with name, status and conclusion, failing first", () => {
  it("groups failing, then pending, then passing, by name within a group", async () => {
    await pane();
    const section = screen.getByTestId("detail-section-checks");
    expect(within(section).getAllByRole("heading")[0].textContent).toBe("Checks");
    const groups = within(section).getAllByTestId("check-group");
    expect(groups.map((g) => g.dataset.group)).toEqual(["failing", "pending", "passing"]);
    const rows = within(section).getAllByTestId("check");
    expect(rows.map((r) => r.dataset.id)).toEqual(["K4", "K2", "K3", "K5", "K1"]);
    expect(rows.map((r) => r.dataset.group)).toEqual(["failing", "failing", "pending", "passing", "passing"]);
  });

  it("each row shows the name, status and conclusion", async () => {
    await pane();
    const cells = screen.getAllByTestId("check").map((r) => [
      within(r).getByTestId("check-name").textContent,
      within(r).getByTestId("check-status").textContent,
      within(r).getByTestId("check-conclusion").textContent,
    ]);
    expect(cells).toEqual([
      ["build", "Completed", "Timed out"],
      ["unit", "Completed", "Failure"],
      ["e2e", "In progress", "—"],
      ["docs", "Completed", "Skipped"],
      ["lint", "Completed", "Success"],
    ]);
    expect(within(screen.getAllByTestId("check")[1]).getByTestId("check-required").textContent).toBe("Required");
  });

  it("shows only the head commit's runs when it has any, else every stored run", () => {
    expect(checkGroups(RUNS, HEAD).flatMap((g) => g.runs.map((r) => r.id))).not.toContain("K6");
    expect(checkGroups([RUNS[5]], HEAD).flatMap((g) => g.runs.map((r) => r.id))).toEqual(["K6"]);
    expect(checkGroups(RUNS, null).flatMap((g) => g.runs.map((r) => r.id))).toContain("K6");
  });

  it.each([
    ["COMPLETED", "FAILURE", "failing"],
    ["COMPLETED", "CANCELLED", "failing"],
    ["COMPLETED", "ACTION_REQUIRED", "failing"],
    ["COMPLETED", "STARTUP_FAILURE", "failing"],
    ["COMPLETED", "failure", "failing"],
    ["QUEUED", null, "pending"],
    [null, null, "pending"],
    ["COMPLETED", "NEUTRAL", "passing"],
    ["COMPLETED", "SUCCESS", "passing"],
  ] as const)("status %s, conclusion %s is %s", (status, conclusion, want) => {
    expect(checkGroup(run("x", "x", status, conclusion))).toBe(want);
  });

  it("words read in sentence case; a missing one is a dash", () => {
    expect(checkWord("IN_PROGRESS")).toBe("In progress");
    expect(checkWord(null)).toBe("—");
    expect(checkWord("  ")).toBe("—");
  });
});

// --- clause 2: open-in-browser through the opener ---
describe("U12 clause 2 (item 119): each check opens in the browser through the opener only", () => {
  it("every check has an Open in browser control: its details page, else the PR's Checks tab", async () => {
    await pane();
    const urls = screen.getAllByTestId("check").map((r) => within(r).getByTestId("check-open").dataset.url);
    expect(urls).toEqual([
      "https://github.com/acme/api/runs/K4",
      "https://github.com/acme/api/runs/K2",
      "https://github.com/acme/api/runs/K3",
      `${PR_URL}/checks`,
      "https://github.com/acme/api/runs/K1",
    ]);
  });

  it("clicking hands the URL to the opener and never navigates or opens a window", async () => {
    const winOpen = vi.spyOn(window, "open").mockImplementation(() => null);
    const before = window.location.href;
    const { open } = await pane();
    const rows = screen.getAllByTestId("check");
    const btn = within(rows[0]).getByTestId("check-open");
    expect(btn.tagName).toBe("BUTTON");
    await fireEvent.click(btn);
    await fireEvent.click(within(rows[3]).getByTestId("check-open"));
    expect(open.mock.calls).toEqual([["https://github.com/acme/api/runs/K4"], [`${PR_URL}/checks`]]);
    expect(winOpen).not.toHaveBeenCalled();
    expect(window.location.href).toBe(before);
    expect(screen.getByTestId("detail-section-checks").querySelector("a[href]")).toBeNull();
  });

  it("a non-web details URL falls back; with no web URL at all there is no control", () => {
    const bad = run("x", "x", "COMPLETED", "SUCCESS", { details_url: "javascript:alert(1)" });
    expect(checkUrl(bad, PR_URL)).toBe(`${PR_URL}/checks`);
    expect(checkUrl(bad, null)).toBeNull();
    render(Checks, { runs: [bad], prUrl: null, open: vi.fn() });
    expect(screen.queryByTestId("check-open")).toBeNull();
  });
});

// --- clause 3: explicit empty state ---
describe("U9 clause 3 (item 119): a PR with no checks says so", () => {
  it("shows the empty state and no groups", async () => {
    await pane([]);
    const section = screen.getByTestId("detail-section-checks");
    expect(within(section).getByTestId("detail-checks-empty").textContent).toBe("No checks reported for this pull request.");
    expect(within(section).queryAllByTestId("check-group")).toHaveLength(0);
  });
});
