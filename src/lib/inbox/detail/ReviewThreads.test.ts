// U9 part 3, U10, U12 (item 118): the detail pane's Review threads section
// and Reviewers panel, and thread links that open through the opener only.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Comment_Serialize, Participant, Review_Serialize, Thread_Serialize } from "../../bindings";
import { isWebUrl } from "../../opener";
import { createViewedStore } from "../../stores/viewed";
import InboxDetail from "../InboxDetail.svelte";
import { inboxRow, prDetail, prSummary } from "../fixtures";
import ReviewThreads from "./ReviewThreads.svelte";
import { reviewerRows, threadPlace, threadUrl } from "./reviewers";

const PR_URL = "https://github.com/acme/api/pull/42";

function cm(id: string, author: string | null, body: string | null, url: string | null = null): Comment_Serialize {
  return { id, author_login: author, body, url, created_at: "2026-11-18T10:00:00Z" };
}
function th(id: string, over: Partial<Thread_Serialize> = {}): Thread_Serialize {
  return { id, path: "src/a.ts", line: 12, is_resolved: false, is_outdated: false, fresh: 0, comments: [], ...over };
}
function rv(id: string, author: string | null, state: string, at: string | null): Review_Serialize {
  return { id, author_login: author, state, commit_sha: null, submitted_at: at };
}
function pt(login: string, role: string, is_team = false): Participant {
  return { login, role, is_team };
}

const THREADS: Thread_Serialize[] = [
  th("T1", {
    comments: [
      cm("C1", "bob", "Rename this?", `${PR_URL}#discussion_r1`),
      cm("C2", "carol", "Done.", `${PR_URL}#discussion_r2`),
    ],
  }),
  th("T2", { path: "README.md", line: null, is_resolved: true, comments: [cm("C3", "dave", "Typo", null)] }),
  th("T3", { path: null, line: null, is_outdated: true, comments: [] }),
];

const PARTICIPANTS: Participant[] = [
  pt("carol", "AUTHOR"),
  pt("acme/core", "REVIEW_REQUESTED", true),
  pt("erin", "REVIEW_REQUESTED"),
  pt("bob", "REVIEWER"),
  pt("dependabot[bot]", "REVIEWER"),
  pt("frank", "MENTIONED"),
];
const REVIEWS: Review_Serialize[] = [
  rv("R1", "bob", "COMMENTED", "2026-11-18T09:00:00Z"),
  rv("R2", "Bob", "APPROVED", "2026-11-18T11:00:00Z"),
  rv("R3", "dependabot[bot]", "CHANGES_REQUESTED", "2026-11-18T10:00:00Z"),
  rv("R4", "gina", "PENDING", null),
];

async function pane(open = vi.fn(async () => true)) {
  const d = prDetail({
    threads: THREADS,
    reviews: REVIEWS,
    summary: prSummary({ url: PR_URL, participants: PARTICIPANTS }),
  });
  const load = vi.fn(async () => ({ ok: d }));
  render(InboxDetail, { row: inboxRow({ node_id: "PR_D" }), viewed: createViewedStore({ now: () => 0 }), load, open });
  await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
  await fireEvent.click(screen.getByRole("tab", { name: /Review threads/ }));
  return { open };
}

afterEach(() => vi.restoreAllMocks());

// --- clause 1: threads with resolved / unresolved state and comments ---
describe("U9 clause 1 (item 118): Review threads list each thread, its state and comments", () => {
  it("one row per stored thread, in stored order, under a Review threads heading", async () => {
    await pane();
    const section = screen.getByTestId("detail-section-threads");
    expect(within(section).getByRole("heading").textContent).toBe("Review threads");
    const rows = within(section).getAllByTestId("thread");
    expect(rows.map((r) => r.dataset.id)).toEqual(["T1", "T2", "T3"]);
  });

  it("each thread shows Resolved or Unresolved, and the tally counts both", async () => {
    await pane();
    const rows = screen.getAllByTestId("thread");
    expect(rows.map((r) => r.dataset.resolved)).toEqual(["false", "true", "false"]);
    expect(rows.map((r) => within(r).getByTestId("thread-state").textContent)).toEqual([
      "Unresolved",
      "Resolved",
      "Unresolved",
    ]);
    expect(screen.getByTestId("detail-threads-tally").textContent?.trim()).toBe("2 unresolved, 1 resolved");
  });

  it("each thread lists its comments with author and body, oldest first", async () => {
    await pane();
    const [t1, t2, t3] = screen.getAllByTestId("thread");
    const c1 = within(t1).getAllByTestId("thread-comment");
    expect(c1.map((c) => c.dataset.id)).toEqual(["C1", "C2"]);
    expect(c1[0].textContent).toContain("bob");
    expect(c1[0].textContent).toContain("Rename this?");
    expect(c1[1].textContent).toContain("carol");
    expect(within(t2).getAllByTestId("thread-comment")[0].textContent).toContain("Typo");
    expect(within(t3).queryAllByTestId("thread-comment")).toHaveLength(0);
    expect(t3.textContent).toContain("No comments stored.");
  });

  it("shows the file and line, General for a thread without a file, and Outdated", async () => {
    await pane();
    const [t1, t2, t3] = screen.getAllByTestId("thread");
    expect(t1.textContent).toContain("src/a.ts:12");
    expect(t2.textContent).toContain("README.md");
    expect(t3.textContent).toContain("General");
    expect(within(t3).getByTestId("thread-outdated")).toBeTruthy();
    expect(within(t1).queryByTestId("thread-outdated")).toBeNull();
    expect(threadPlace(th("x", { path: "p", line: 0 }))).toBe("p:0");
  });

  it("no threads says so", async () => {
    render(ReviewThreads, { threads: [], prUrl: PR_URL, open: vi.fn() });
    expect(screen.getByTestId("detail-threads-empty").textContent).toBe("No review threads.");
    expect(screen.queryByTestId("detail-threads")).toBeNull();
  });
});

// --- clause 2: reviewers panel with users, teams and bots ---
describe("U10 clause 2 (item 118): the Reviewers panel lists users, teams and bots with review states", () => {
  it("lists every requested or reviewing login once: users, then teams, then bots", async () => {
    await pane();
    const section = screen.getByTestId("detail-section-reviewers");
    expect(within(section).getByRole("heading").textContent).toBe("Reviewers");
    const rows = within(section).getAllByTestId("reviewer");
    expect(rows.map((r) => [r.dataset.login, r.dataset.kind])).toEqual([
      ["bob", "user"],
      ["erin", "user"],
      ["gina", "user"],
      ["acme/core", "team"],
      ["dependabot[bot]", "bot"],
    ]);
    // The author and a mention are not reviewers.
    expect(rows.some((r) => r.dataset.login === "carol" || r.dataset.login === "frank")).toBe(false);
  });

  it("each shows its latest submitted review state, else pending or requested", async () => {
    await pane();
    const states = Object.fromEntries(
      screen.getAllByTestId("reviewer").map((r) => [r.dataset.login, within(r).getByTestId("reviewer-state").textContent]),
    );
    expect(states).toEqual({
      bob: "Approved",
      erin: "Review requested",
      gina: "Pending",
      "acme/core": "Review requested",
      "dependabot[bot]": "Changes requested",
    });
    const kinds = screen.getAllByTestId("reviewer").map((r) => within(r).getByTestId("reviewer-kind").textContent);
    expect(kinds).toEqual(["User", "User", "User", "Team", "Bot"]);
  });

  it("the latest review wins whatever the stored order, and logins merge in any case", () => {
    const rows = reviewerRows(
      [pt("Bob", "REVIEW_REQUESTED")],
      [rv("b", "bob", "APPROVED", "2026-11-18T11:00:00Z"), rv("a", "BOB", "CHANGES_REQUESTED", "2026-11-18T09:00:00Z")],
    );
    expect(rows).toEqual([{ login: "Bob", kind: "user", state: "APPROVED", requested: true, canAsk: false }]);
  });

  it("blank logins are skipped; no reviewers says so", () => {
    expect(reviewerRows([pt(" ", "REVIEWER")], [rv("x", null, "APPROVED", "2026-11-18T09:00:00Z")])).toEqual([]);
  });
});

// --- clause 3: open-in-browser through the opener, never navigating ---
describe("U12 clause 3 (item 118): each thread opens in the browser through the opener only", () => {
  it("every thread with a known URL has an Open in browser control", async () => {
    await pane();
    const opens = screen.getAllByTestId("thread").map((t) => within(t).getByTestId("thread-open").dataset.url);
    // T1 uses its first comment's link; T2 and T3 have none, so the PR's.
    expect(opens).toEqual([`${PR_URL}#discussion_r1`, PR_URL, PR_URL]);
  });

  it("clicking hands the URL to the opener and never navigates or opens a window", async () => {
    const winOpen = vi.spyOn(window, "open").mockImplementation(() => null);
    const before = window.location.href;
    const { open } = await pane();
    const [t1, t2] = screen.getAllByTestId("thread");
    const btn = within(t1).getByTestId("thread-open");
    expect(btn.tagName).toBe("BUTTON");
    expect(btn.getAttribute("href")).toBeNull();
    await fireEvent.click(btn);
    await fireEvent.click(within(t2).getByTestId("thread-open"));
    expect(open.mock.calls).toEqual([[`${PR_URL}#discussion_r1`], [PR_URL]]);
    expect(winOpen).not.toHaveBeenCalled();
    expect(window.location.href).toBe(before);
    expect(screen.getByTestId("detail-section-threads").querySelector("a[href]")).toBeNull();
  });

  it("a non-web comment URL is skipped; with no web URL at all there is no control", () => {
    expect(threadUrl(th("x", { comments: [cm("c", "a", "b", "javascript:alert(1)")] }), PR_URL)).toBe(PR_URL);
    expect(threadUrl(th("x"), "file:///etc/passwd")).toBeNull();
    render(ReviewThreads, { threads: [th("T9")], prUrl: null, open: vi.fn() });
    expect(screen.queryByTestId("thread-open")).toBeNull();
  });

  it("the opener accepts http and https only", () => {
    expect(isWebUrl("https://github.com/x")).toBe(true);
    expect(isWebUrl("http://example.com")).toBe(true);
    for (const bad of ["javascript:alert(1)", "file:///x", "", null, "not a url"]) expect(isWebUrl(bad)).toBe(false);
  });
});

describe("review thread navigator", () => {
  it("Next and Previous unresolved move focus through unresolved threads only, wrapping", async () => {
    render(ReviewThreads, { props: { threads: THREADS, prUrl: PR_URL } });
    const ids = () => (document.activeElement as HTMLElement | null)?.dataset.id;
    await fireEvent.click(screen.getByTestId("thread-next"));
    expect(ids()).toBe("T1");
    await fireEvent.click(screen.getByTestId("thread-next"));
    expect(ids()).toBe("T3");
    await fireEvent.click(screen.getByTestId("thread-next"));
    expect(ids()).toBe("T1");
    await fireEvent.click(screen.getByTestId("thread-prev"));
    expect(ids()).toBe("T3");
  });

  it("offers no navigator when every thread is resolved", () => {
    render(ReviewThreads, { props: { threads: [th("R1", { is_resolved: true })], prUrl: PR_URL } });
    expect(screen.queryByTestId("thread-next")).toBeNull();
  });
});

describe("U68: answering and resolving from the detail pane", () => {
  const talk = (r: { ok: null } | { error: "NotSent" } = { ok: null }) => ({ sendReply: vi.fn(async () => r), resolveThread: vi.fn(async () => r), refresh: vi.fn(async () => ({ ok: "Started" as const })) });

  it("shows the answer and the new state until the sync brings them", async () => {
    const t = talk();
    render(ReviewThreads, { threads: [THREADS[0]], prId: "PR_1", talk: t as never });
    await fireEvent.click(screen.getByTestId("detail-reply"));
    await fireEvent.input(screen.getByLabelText("Your reply"), { target: { value: "Done" } });
    await fireEvent.click(screen.getByTestId("reply-send"));
    await screen.findByText("Done");
    expect(t.sendReply).toHaveBeenCalledWith("PR_1", THREADS[0].id, "Done");
    const was = screen.getByTestId("thread-state").textContent;
    await fireEvent.click(screen.getByTestId("detail-resolve"));
    await vi.waitFor(() => expect(screen.getByTestId("thread-state").textContent).not.toBe(was));
    expect(screen.getByText("Done")).toBeTruthy();
    expect(t.refresh).toHaveBeenCalledTimes(2);
  });

  it("keeps the words when they were not sent, also after closing", async () => {
    const t = talk({ error: "NotSent" });
    const props = { threads: [THREADS[0]], prId: "PR_1", talk: t as never };
    const { unmount } = render(ReviewThreads, props);
    await fireEvent.click(screen.getByTestId("detail-reply"));
    await fireEvent.input(screen.getByLabelText("Your reply"), { target: { value: "Later" } });
    await fireEvent.click(screen.getByTestId("reply-send"));
    await screen.findByText(/Nothing was sent/);
    unmount();
    render(ReviewThreads, props);
    await fireEvent.click(screen.getByTestId("detail-reply"));
    expect((screen.getByLabelText("Your reply") as HTMLTextAreaElement).value).toBe("Later");
  });
});
