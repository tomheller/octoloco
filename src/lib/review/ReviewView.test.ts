// U58 to U65: the review view on a mock api.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReviewData_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import { wordAround } from "./names";
import ReviewView from "./ReviewView.svelte";

const pr = { node_id: "PR_1", repo_id: 3, repo_full_name: "acme/web", number: 1, title: "Add billing" };
const F = (path: string, over = {}) => ({
  path, old_path: null, status: "modified", additions: 1, deletions: 1, old_blob: `${path}@1`, new_blob: `${path}@2`,
  binary: false, image: false, submodule: false, viewed: false, kind: "core", rank: 0, ...over,
});
const review = (over: Partial<ReviewData_Serialize> = {}): ReviewData_Serialize => ({
  head: "a".repeat(40), files: [F("a.ts"), F("b.ts"), F("lib/c.ts")], since: null, mark: null, offline: false, merged: false, own: false, drafts: [], summary: "", threads: [], more_threads: false, body: null, talk: { said: [], more: false }, ...over,
});

let api: ReturnType<typeof mockApi>;
beforeEach(() => {
  localStorage.clear();
  Element.prototype.scrollIntoView = vi.fn();
  api = mockApi();
  api.reviewFileImpl = async (o) => ({ ok: { Text: { old: "1\n2\n3\n", new: `1\nnew ${o}\n3\nlast\n`, changes: [{ old_start: 1, old_count: 1, new_start: 1, new_count: 1 }, { old_start: 3, old_count: 0, new_start: 3, new_count: 1 }] } } });
});
afterEach(cleanup);

const open = async (data = review(), onclose = vi.fn()) => {
  api.openReviewImpl = async () => ({ ok: data });
  render(ReviewView, { api, pr, onclose });
  await screen.findByTestId("review-progress");
  return onclose;
};
const press = (key: string) => fireEvent.keyDown(window, { key });
const at = () => screen.getByTestId("review-path").textContent!.trim();
const rows = () => screen.getAllByTestId("diff-row").map((r) => r.textContent!.replace(/\s+/g, " ").trim());

describe("review view", () => {
  it("shows the first file's changes, unified, then side by side", async () => {
    await open();
    expect(at()).toBe("lib/c.ts");
    await screen.findByTestId("text-diff");
    expect(rows()).toHaveLength(5);
    expect(rows()[1]).toMatch(/Removed: ?2/);
    await press("u");
    expect(screen.getByTestId("text-diff").dataset.mode).toBe("split");
    expect(rows()).toHaveLength(4);
    expect(JSON.parse(localStorage.getItem("octoloco.review.view")!).mode).toBe("split");
  });

  it("walks changes with n and p, on into the next file and back", async () => {
    await open();
    await screen.findByTestId("text-diff");
    await press("n");
    await press("n");
    expect(at()).toBe("lib/c.ts");
    await press("n");
    expect(at()).toBe("a.ts");
    await screen.findByTestId("text-diff");
    await press("p");
    expect(at()).toBe("lib/c.ts");
    await press("j");
    await press("j");
    await press("j");
    expect(at()).toBe("b.ts");
  });

  it("does not skip a file that is still being read", async () => {
    let answer = () => {};
    const ready = api.reviewFileImpl;
    api.reviewFileImpl = async (...a) => (await new Promise<void>((r) => (answer = r)), ready(...a));
    await open(review({ files: [F("a.ts"), F("b.ts")] }));
    await press("n");
    expect(at()).toBe("a.ts");
    answer();
    await screen.findByTestId("text-diff");
  });

  it("v marks a file viewed in its version and goes to the next one left", async () => {
    await open(review({ files: [F("a.ts"), F("b.ts", { viewed: true }), F("c.ts"), F("gone.ts", { new_blob: null })] }));
    await press("v");
    expect(at()).toBe("c.ts");
    expect(screen.getByTestId("review-progress").textContent).toBe("2 of 4 viewed");
    await press("v");
    await press("v");
    expect(api.setFileViewedCalls).toEqual([["PR_1", "a.ts", "a.ts@2"], ["PR_1", "c.ts", "c.ts@2"], ["PR_1", "gone.ts", "gone.ts@1"]]);
    await press("v");
    expect(api.setFileViewedCalls.at(-1)).toEqual(["PR_1", "gone.ts", null]);
  });

  it("takes a viewed mark back when it could not be saved", async () => {
    await open();
    api.setFileViewed = async () => ({ error: "Database" });
    await press("v");
    await screen.findByText("That could not be saved.");
    expect(screen.getByTestId("review-progress").textContent).toBe("0 of 3 viewed");
  });

  it("starts with what changed since my review and can show all", async () => {
    await open(review({ since: { at: "2026-12-01T10:00:00Z", on_github: true, files: [F("b.ts", { old_blob: "mid" })], exact: false } }));
    expect(at()).toBe("b.ts");
    expect(screen.getAllByTestId("review-file")).toHaveLength(1);
    screen.getByTestId("review-inexact");
    // Viewed here is viewed in the whole list too: it is the same version.
    await press("v");
    await press("s");
    expect(screen.getByTestId("review-progress").textContent).toBe("1 of 3 viewed");
    expect(screen.queryByTestId("review-inexact")).toBeNull();
  });

  it("shows everything when nothing is new, or the reviewed version is lost", async () => {
    await open(review({ since: { at: "2026-12-01T10:00:00Z", on_github: false, files: [], exact: true } }));
    expect(screen.getAllByTestId("review-file")).toHaveLength(3);
    await press("s");
    expect(screen.getByTestId("review-empty").textContent).toContain("Nothing changed since your review");
    cleanup();
    await open(review({ since: { at: "2026-12-01T10:00:00Z", on_github: true, files: null, exact: false } }));
    expect((screen.getByTestId("scope-since") as HTMLButtonElement).disabled).toBe(true);
  });

  it("marks the head reviewed, and undo puts the earlier mark back", async () => {
    const mark = { head: "b".repeat(40), at: "2026-12-01T10:00:00Z" };
    await open(review({ mark }));
    await press("r");
    await fireEvent.click(screen.getByLabelText(/Only mark as reviewed/));
    await fireEvent.click(screen.getByTestId("submit"));
    await screen.findByTestId("review-marked");
    await fireEvent.click(screen.getByText("Undo"));
    await waitFor(() => expect(screen.queryByTestId("review-marked")).toBeNull());
    expect(api.submitReviewCalls).toEqual([]);
    expect(api.setReviewedCalls[0][1]!.head).toBe("a".repeat(40));
    expect(api.setReviewedCalls[1]).toEqual(["PR_1", mark]);
  });

  it("asks for the diff again without whitespace", async () => {
    const read = vi.fn(api.reviewFileImpl);
    api.reviewFileImpl = read;
    await open(review({ files: [F("a.ts")] }));
    await screen.findByTestId("text-diff");
    await press("h");
    await waitFor(() => expect(read).toHaveBeenLastCalledWith("a.ts@1", "a.ts@2", true));
  });

  it("filters files without firing keys, and closes on Esc", async () => {
    const onclose = await open();
    const box = screen.getByLabelText("Filter files");
    await fireEvent.input(box, { target: { value: "c.t" } });
    expect(screen.getAllByTestId("review-file")).toHaveLength(1);
    await fireEvent.keyDown(box, { key: "v" });
    expect(api.setFileViewedCalls).toEqual([]);
    await fireEvent.keyDown(box, { key: "Escape" });
    expect(onclose).not.toHaveBeenCalled();
    expect(screen.getAllByTestId("review-file")).toHaveLength(3);
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("says plainly when there is no text to compare", async () => {
    await open(review({ files: [F("r.ts", { old_path: "q.ts", status: "renamed", old_blob: "same", new_blob: "same" })] }));
    screen.getByText("Renamed without other changes.");
    cleanup();
    await open(review({ files: [F("x.bin", { binary: true })] }));
    screen.getByText(/A binary file/);
  });

  it("offers to clone, then reads the changes", async () => {
    api.openReviewImpl = async () => ({ error: "NotCloned" });
    api.cloneRepoImpl = async () => ({ ok: "/code/acme/web" });
    render(ReviewView, { api, pr, onclose: vi.fn() });
    const button = await screen.findByTestId("review-clone");
    api.openReviewImpl = async () => ({ ok: review() });
    await fireEvent.click(button);
    await screen.findByTestId("review-progress");
    expect(api.cloneRepoCalls).toEqual([3]);
  });

  it("lets a clone go on when closed", async () => {
    api.openReviewImpl = async () => ({ error: "NotCloned" });
    api.cloneRepoImpl = () => new Promise(() => {});
    render(ReviewView, { api, pr, onclose: vi.fn() });
    await fireEvent.click(await screen.findByTestId("review-clone"));
    cleanup();
    expect(api.cancelCloneRepoCalls).toEqual([]);
  });

  it("explains a failure and tries again", async () => {
    api.openReviewImpl = async () => ({ error: "Fetch" });
    render(ReviewView, { api, pr, onclose: vi.fn() });
    expect((await screen.findByTestId("review-problem")).dataset.code).toBe("Fetch");
    api.openReviewImpl = async () => ({ ok: review() });
    await fireEvent.click(screen.getByText("Try again"));
    await screen.findByTestId("review-progress");
  });
});

const at1 = (line: number, old = false) => ({ old, line });
const L = (a: number, b = a, old = false) => ({ Lines: { start: at1(a, old), end: at1(b, old) } });
const draft = (over = {}) => ({ id: 7, path: "a.ts", anchor: L(2), body: "Why?", placed: true, reply_to: null, private: false, staged_by: null, ...over });
const one = (over: Partial<ReviewData_Serialize> = {}) => review({ files: [F("a.ts"), F("b.ts")], ...over });
const number = (row: number, cell = 1) => screen.getAllByTestId("diff-row")[row].querySelectorAll<HTMLElement>(".no")[cell];
const type = (text: string) => fireEvent.input(screen.getByPlaceholderText(/Write a comment/), { target: { value: text } });

describe("comments", () => {
  // Rows: 1 | -2 | +new | 3 | +last
  const ready = async (data = one()) => {
    await open(data);
    await screen.findByTestId("text-diff");
    await waitFor(() => expect(number(0).classList.contains("can")).toBe(true));
  };

  it("comments on one line, and on several by dragging or shift-click", async () => {
    await ready();
    await fireEvent.pointerDown(number(2), { button: 0 });
    await fireEvent.pointerUp(window);
    screen.getByText("Line 2");
    await type("Why?");
    await fireEvent.click(screen.getByTestId("composer-save"));
    await screen.findByTestId("draft");
    expect(api.draftCalls).toEqual([["add", "PR_1", { path: "a.ts", old_blob: "a.ts@1", new_blob: "a.ts@2", anchor: L(2), body: "Why?", reply_to: null, private: false }]]);

    await fireEvent.pointerDown(number(4), { button: 0 });
    await fireEvent.pointerMove(number(2));
    await fireEvent.pointerUp(window);
    screen.getByText("Lines 2 to 4");
    await fireEvent.click(screen.getByText("Cancel"));
    await fireEvent.pointerDown(number(3), { button: 0, shiftKey: true });
    await fireEvent.pointerUp(window);
    screen.getByText("Lines 3 to 4");
    // From a removed line to an added one.
    await fireEvent.pointerDown(number(1, 0), { button: 0 });
    await fireEvent.pointerMove(number(2));
    await fireEvent.pointerUp(window);
    screen.getByText("Old line 2 to new line 2");
  });

  it("takes comments only where GitHub does", async () => {
    api.commentHunksImpl = async () => ({ ok: [{ old_start: 0, old_count: 2, new_start: 0, new_count: 2 }, { old_start: 3, old_count: 0, new_start: 3, new_count: 1 }] });
    await ready();
    await fireEvent.pointerDown(number(3), { button: 0 });
    await fireEvent.pointerUp(window);
    expect(screen.queryByTestId("composer")).toBeNull();
    // A drag into another stretch stops at the end of the first.
    await fireEvent.pointerDown(number(0), { button: 0 });
    await fireEvent.pointerMove(number(2));
    await fireEvent.pointerMove(number(4));
    await fireEvent.pointerUp(window);
    screen.getByText("Lines 1 to 2");
  });

  it("c comments on the change, f on the file; typing fires no keys", async () => {
    await ready();
    await press("c");
    screen.getByText("Line 2");
    await fireEvent.keyDown(screen.getByPlaceholderText(/Write a comment/), { key: "v" });
    expect(api.setFileViewedCalls).toEqual([]);
    await press("f");
    screen.getByText("Whole file");
    await type("In general");
    await fireEvent.keyDown(screen.getByPlaceholderText(/Write a comment/), { key: "Enter", ctrlKey: true });
    await screen.findByTestId("draft");
    expect(api.draftCalls[0][2]).toMatchObject({ anchor: "File", body: "In general" });
  });

  it("never loses what was typed", async () => {
    await ready();
    await press("c");
    await type("Half a thought");
    // Esc does not throw it away; leaving the file keeps it.
    await fireEvent.keyDown(screen.getByPlaceholderText(/Write a comment/), { key: "Escape" });
    screen.getByTestId("composer");
    await press("j");
    await waitFor(() => expect(api.draftCalls).toHaveLength(1));
    expect(api.draftCalls[0][2]).toMatchObject({ path: "a.ts", body: "Half a thought" });
    await press("k");
    await screen.findByText("Half a thought");
    // An empty one just goes.
    await press("c");
    await press("j");
    expect(api.draftCalls).toHaveLength(1);
  });

  it("brings a comment back when it could not be kept, and sends nothing without it", async () => {
    await ready();
    await press("c");
    await type("Precious");
    api.addReviewDraft = async () => ({ error: "Database" as const });
    await press("r");
    await waitFor(() => expect((screen.getByPlaceholderText(/Write a comment/) as HTMLTextAreaElement).value).toBe("Precious"));
    await fireEvent.click(screen.getByLabelText(/^Approve/));
    await fireEvent.click(screen.getByTestId("submit"));
    expect((await screen.findByTestId("submit-error")).dataset.code).toBe("Local");
    expect(api.submitReviewCalls).toEqual([]);
  });

  it("edits and deletes a waiting comment, and places a lost one on the file", async () => {
    await ready(one({ drafts: [draft(), draft({ id: 8, body: "Lost", placed: false })] }));
    expect(screen.getAllByTestId("draft").map((e) => e.dataset.placed)).toEqual(["false", "true"]);
    await fireEvent.click(screen.getByTestId("draft-on-file"));
    await waitFor(() => expect(screen.queryByTestId("draft-on-file")).toBeNull());
    expect(api.draftCalls[0]).toEqual(["update", "PR_1", 8, "Lost", true]);
    await fireEvent.click(screen.getAllByText("Edit")[1]);
    await type("Why not?");
    await fireEvent.click(screen.getByText("Save"));
    await screen.findByText("Why not?");
    expect(api.draftCalls[1]).toEqual(["update", "PR_1", 7, "Why not?", false]);
    await fireEvent.click(screen.getAllByText("Delete")[0]);
    await waitFor(() => expect(screen.getAllByTestId("draft")).toHaveLength(1));
  });

  it("suggests a change of the picked lines (U66)", async () => {
    await ready();
    await press("c");
    const code = (screen.getAllByTestId("diff-row")[2].querySelector(".line")!.textContent ?? "").trim();
    await type("Shorter:");
    await fireEvent.click(screen.getByTestId("suggest"));
    const box = screen.getByPlaceholderText(/Write a comment/) as HTMLTextAreaElement;
    expect(box.value).toContain("Shorter:\n\n```suggestion\n");
    expect(box.value).toContain(code);
    // Unchanged, it says nothing, and there is one at most.
    expect((screen.getByTestId("composer-save") as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByTestId("suggest") as HTMLButtonElement).disabled).toBe(true);
    const body = "Shorter:\n\n```suggestion\nx()\n```";
    await type(body);
    await fireEvent.click(screen.getByTestId("composer-save"));
    const shown = await screen.findByTestId("suggestion");
    expect(shown.querySelector(".was")!.textContent).toContain(code);
    expect(shown.querySelector(".now")!.textContent).toBe("+x()");
    expect(screen.getByTestId("draft").textContent).toContain("Shorter:");
    expect(api.draftCalls[0][2]).toMatchObject({ anchor: L(2), body });
  });

  it("keeps no suggestion nobody changed, and offers none on removed lines or files", async () => {
    await ready();
    await press("c");
    await fireEvent.keyDown(screen.getByPlaceholderText(/Write a comment/), { key: "g", ctrlKey: true });
    await waitFor(() => expect((screen.getByPlaceholderText(/Write a comment/) as HTMLTextAreaElement).value).toContain("```suggestion"));
    await fireEvent.pointerDown(number(1, 0), { button: 0 });
    await fireEvent.pointerUp(window);
    screen.getByText("Old line 2");
    expect((screen.getByTestId("suggest") as HTMLButtonElement).disabled).toBe(true);
    await press("f");
    expect(screen.queryByTestId("suggest")).toBeNull();
    expect(api.draftCalls).toEqual([]);
  });

  it("says when GitHub could not apply a suggestion", async () => {
    await ready(one({ drafts: [draft({ anchor: "File", body: "```suggestion\nx\n```" })] }));
    screen.getByTestId("cannot-apply");
  });

  it("shows threads from GitHub at their lines, unfolding those", async () => {
    const big = Array.from({ length: 60 }, (_, i) => `l${i}`).join("\n") + "\n";
    api.reviewFileImpl = async () => ({ ok: { Text: { old: big, new: big.replace("l5\n", "L5\n"), changes: [{ old_start: 5, old_count: 1, new_start: 5, new_count: 1 }] } } });
    const t = (id: string, over = {}) => ({ id, path: "a.ts", anchor: L(40), resolved: false, outdated: false, done: false, fresh: 0, notes: [{ author: "ann", body: `Says ${id}`, at: "2026-12-01T10:00:00Z", url: null, whole: false, apply: null }], ...over });
    await open(one({ threads: [t("T1"), t("T2", { anchor: "File", outdated: true }), t("T3", { path: "b.ts" })] }));
    await screen.findByText("Says T1");
    expect(screen.getAllByTestId("gh-thread")).toHaveLength(2);
    screen.getByText("Outdated");
    expect(rows().some((r) => r.includes("l39"))).toBe(true);
  });
});

describe("finish review", () => {
  it("sends the comments, the summary and the verdict once, then clears", async () => {
    await open(one({ drafts: [draft()], summary: "Nearly" }));
    expect(screen.getByTestId("finish-open").textContent).toContain("1");
    // A comment being written is part of it.
    await press("f");
    await type("And this");
    await fireEvent.click(screen.getByTestId("finish-open"));
    await screen.findByText("2 comments");
    const box = screen.getByTestId("summary") as HTMLTextAreaElement;
    expect(box.value).toBe("Nearly");
    await fireEvent.input(box, { target: { value: "Nearly there" } });
    await fireEvent.click(screen.getByLabelText(/^Request changes/));
    await fireEvent.click(screen.getByTestId("submit"));
    expect((await screen.findByTestId("review-sent")).textContent).toBe("Changes requested");
    // The summary is stored before the review goes.
    expect(api.draftCalls.at(-1)).toEqual(["summary", "PR_1", "Nearly there"]);
    expect(api.submitReviewCalls).toEqual([["PR_1", "a".repeat(40), "RequestChanges", false]]);
    expect(screen.queryByTestId("draft")).toBeNull();
    expect(screen.queryByTestId("finish")).toBeNull();
    await waitFor(() => expect(api.calls.refresh).toBe(1));
  });

  it("shows sent comments at once, then as GitHub has them after the sync", async () => {
    await open(one({ drafts: [draft()] }));
    await press("r");
    await fireEvent.click(screen.getByTestId("submit"));
    await waitFor(() => expect(screen.getByTestId("gh-thread").textContent).toMatch(/You.*Why\?/s));
    const done = { ok: true, started_at: "", finished_at: "", orgs: [] } as never;
    // A sync that does not have them yet changes nothing.
    api.openReviewImpl = async () => ({ ok: one() });
    api.emitDone(done);
    await new Promise((r) => setTimeout(r));
    screen.getByTestId("gh-thread");
    api.openReviewImpl = async () => ({ ok: one({ threads: [{ id: "T9", path: "a.ts", anchor: L(2), resolved: false, outdated: false, done: false, fresh: 0, notes: [{ author: "tom", body: "Why?", at: "2026-12-01T10:00:00Z", url: null, whole: false, apply: null }] }] }) });
    api.emitDone(done);
    await waitFor(() => expect(screen.getByTestId("gh-thread").textContent).toContain("tom"));
  });

  it("asks for words where GitHub does, and allows no verdict on my own", async () => {
    await open(one({ own: true }));
    await press("r");
    expect((screen.getByTestId("submit") as HTMLButtonElement).disabled).toBe(true);
    screen.getByTestId("submit-blocked");
    expect((screen.getByLabelText(/^Approve/) as HTMLInputElement).disabled).toBe(true);
    cleanup();
    await open(one());
    await press("r");
    await fireEvent.click(screen.getByLabelText(/^Approve/));
    expect((screen.getByTestId("submit") as HTMLButtonElement).disabled).toBe(false);
  });

  it("does not send while a comment has no place", async () => {
    await open(one({ drafts: [draft({ placed: false })] }));
    await press("r");
    await fireEvent.click(screen.getByLabelText(/^Approve/));
    expect((screen.getByTestId("submit") as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByLabelText(/^Delete comment/));
    await waitFor(() => expect((screen.getByTestId("submit") as HTMLButtonElement).disabled).toBe(false));
  });

  it("says when new commits arrived, and keeps everything on a failure", async () => {
    await open(one({ drafts: [draft()] }));
    api.submitReviewImpl = async () => ({ error: "Moved" });
    await press("r");
    await fireEvent.click(screen.getByTestId("submit"));
    expect((await screen.findByTestId("submit-error")).dataset.code).toBe("Moved");
    api.submitReviewImpl = async () => ({ error: "NotSent" });
    await fireEvent.click(screen.getByTestId("submit-anyway"));
    await waitFor(() => expect(screen.getByTestId("submit-error").dataset.code).toBe("NotSent"));
    expect(api.submitReviewCalls.map((c) => c[3])).toEqual([false, true]);
    expect(screen.getAllByTestId("draft")).toHaveLength(1);
  });
});

describe("images", () => {
  const pic = (over = {}) => F("a.png", { image: true, binary: true, ...over });
  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
    vi.stubGlobal("Image", class {
      onload: (() => void) | null = null;
      naturalWidth = 0;
      naturalHeight = 0;
      set src(url: string) {
        this.naturalWidth = url.includes("@2") ? 20 : 10;
        this.naturalHeight = 10;
        queueMicrotask(() => this.onload?.());
      }
    });
    api.reviewImageImpl = async (_p, blob) => ({ ok: { Data: { url: `data:image/png,${blob}`, bytes: 2048 } } });
  });
  afterEach(() => vi.unstubAllGlobals());

  it("compares two versions four ways, by button and by key", async () => {
    await open(review({ files: [pic()] }));
    await waitFor(() => expect(screen.getAllByTestId("image-size").map((e) => e.textContent)).toEqual(["10 × 10 · 2.0 KB", "20 × 10 · 2.0 KB"]));
    expect(screen.getByTestId("image-resized").textContent).toContain("10 × 10 to 20 × 10");
    const mode = () => screen.getByTestId("image-diff").dataset.mode;
    await press("2");
    expect(mode()).toBe("onion");
    expect(screen.getAllByRole("img").map((i) => i.style.opacity)).toEqual(["0.5", "0.5"]);
    await press("3");
    expect(mode()).toBe("swipe");
    expect(screen.getAllByRole("img")[1].style.clipPath).toBe("inset(0 0 0 10px)");
    await fireEvent.click(screen.getByText("Pixel diff"));
    expect(mode()).toBe("pixels");
    // jsdom draws nothing: the view says so and does not break.
    await screen.findByText(/pixels of this image cannot be read/);
  });

  it("shows an added image alone", async () => {
    localStorage.setItem("octoloco.review.view", '{"image":"swipe"}');
    await open(review({ files: [pic({ old_blob: null, status: "added" })] }));
    await screen.findByTestId("image-size");
    expect(screen.getByTestId("image-diff").dataset.mode).toBe("side");
    expect((screen.getByText("Onion") as HTMLButtonElement).disabled).toBe(true);
  });

  it("says when a version is in LFS only", async () => {
    api.reviewImageImpl = async () => ({ ok: "Lfs" });
    await open(review({ files: [pic()] }));
    expect(await screen.findAllByText(/Git LFS/)).toHaveLength(2);
  });

  it("shows an SVG as image or code", async () => {
    await open(review({ files: [F("i.svg", { image: true })] }));
    screen.getByTestId("image-diff");
    await fireEvent.click(screen.getByTestId("as-text"));
    await screen.findByTestId("text-diff");
  });

  it("marks an area of one version and comments on it", async () => {
    await open(review({ files: [pic()] }));
    await screen.findAllByTestId("image-size");
    await press("c");
    const layer = screen.getAllByTestId("area-layer").find((e) => e.dataset.old === "false")!;
    // On screen at ten times its size of 20 x 10.
    layer.getBoundingClientRect = () => ({ left: 100, top: 100, width: 200, height: 100 }) as DOMRect;
    const at = (x: number, y: number) => ({ button: 0, clientX: x, clientY: y, pointerId: 1 });
    // A click is not an area.
    await fireEvent.pointerDown(layer, at(120, 120));
    await fireEvent.pointerUp(layer, at(121, 121));
    expect(screen.queryByTestId("composer")).toBeNull();
    await fireEvent.pointerDown(layer, at(160, 150));
    await fireEvent.pointerMove(layer, at(110, 110));
    await fireEvent.pointerUp(layer, at(110, 110));
    screen.getByText("Area of the new version, 5 × 4 px");
    await type("Too dark");
    await fireEvent.click(screen.getByTestId("composer-save"));
    await screen.findByTestId("draft");
    expect(api.draftCalls[0][2]).toMatchObject({ anchor: { Area: { old: false, x: 1, y: 1, width: 5, height: 4, image_width: 20, image_height: 10 } }, body: "Too dark" });
    expect(screen.getByTestId("area").textContent).toBe("1");
    // The new version's areas show in the other views too.
    await press("2");
    screen.getByTestId("area");
  });

  it("Esc leaves drawing before it leaves the view", async () => {
    const onclose = await open(review({ files: [pic()] }));
    await screen.findAllByTestId("image-size");
    await press("c");
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(onclose).not.toHaveBeenCalled();
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(onclose).toHaveBeenCalled();
  });
});

describe("in a review session (U67)", () => {
  const inSession = async (next: () => Promise<boolean>) => {
    api.openReviewImpl = async () => ({ ok: review({ summary: "Looks good" }) });
    const onsent = vi.fn();
    render(ReviewView, { api, pr, onclose: vi.fn(), onsent, said: "Approved: acme/web#9", session: { id: "PR_1", at: 1, total: 3, elapsed: 65, budget: 1800, paused: false, next } });
    await screen.findByTestId("review-progress");
    return onsent;
  };

  it("shows where the session is, and sending a review moves it on", async () => {
    const next = vi.fn(async () => true);
    const onsent = await inSession(next);
    expect(screen.getByTestId("review-session").textContent!.trim()).toBe("1 of 3 · 1:05 of 30:00");
    screen.getByTestId("review-said");
    await press("r");
    await fireEvent.click(screen.getByTestId("submit"));
    await waitFor(() => expect(next).toHaveBeenCalledWith("done"));
    expect(onsent).toHaveBeenCalledWith("Comments sent: acme/web#1");
  });

  it("does not move on when the review was not sent", async () => {
    const next = vi.fn(async () => true);
    await inSession(next);
    api.submitReviewImpl = async () => ({ error: "NotSent" });
    await press("r");
    await fireEvent.click(screen.getByTestId("submit"));
    await screen.findByText(/Nothing was sent/);
    expect(next).not.toHaveBeenCalled();
  });

  it("skips without sending, and says when the inbox could not be changed", async () => {
    const next = vi.fn(async () => false);
    await inSession(next);
    await fireEvent.click(screen.getByTestId("session-skip"));
    await fireEvent.click(screen.getByTestId("session-done"));
    expect(next.mock.calls).toEqual([["skipped"], ["done"]]);
    await screen.findByText("That could not be saved.");
    expect(api.submitReviewCalls).toEqual([]);
  });
});

describe("answering threads, notes and saved replies (U68 to U70)", () => {
  const gh = (over = {}) => ({ id: "T1", path: "a.ts", anchor: L(2), resolved: false, outdated: false, done: false, fresh: 0, notes: [{ author: "ann", body: "Why?", at: "2026-12-01T00:00:00Z", url: "https://github.com/acme/web/pull/1#r1", whole: false, apply: null }], ...over });
  const write = (t: string) => fireEvent.input(screen.getByRole("textbox", { name: /^Comment on/ }), { target: { value: t } });
  const start = async (over: Partial<ReviewData_Serialize>) => {
    await open(review({ files: [F("a.ts")], ...over }));
    await screen.findByTestId("text-diff");
  };

  it("adds an answer to the review, under its thread", async () => {
    await start({ threads: [gh()] });
    await fireEvent.click(await screen.findByTestId("thread-reply"));
    await write("Because.");
    await fireEvent.click(screen.getByTestId("composer-save"));
    await waitFor(() => expect(screen.getByTestId("draft").closest('[data-testid="gh-thread"]')).not.toBeNull());
    expect(api.draftCalls[0]).toEqual(["add", "PR_1", { path: "a.ts", old_blob: "a.ts@1", new_blob: "a.ts@2", anchor: "File", body: "Because.", reply_to: "T1", private: false }]);
    expect(screen.getByTestId("finish-open").textContent).toContain("1");
    expect(api.talkCalls).toEqual([]);
    // Sent: it is part of the thread now.
    await press("r");
    await fireEvent.click(screen.getByTestId("submit"));
    await screen.findByTestId("review-sent");
    expect(screen.queryByTestId("draft")).toBeNull();
    expect(screen.getByTestId("gh-thread").textContent).toContain("Because.");
  });

  it("sends an answer at once, and keeps the words when that fails", async () => {
    await start({ threads: [gh()] });
    await fireEvent.click(await screen.findByTestId("thread-reply"));
    await write("Because.");
    api.talkImpl = async () => ({ error: "NotSent" });
    await fireEvent.click(screen.getByTestId("composer-second"));
    await screen.findByText(/Nothing was sent/);
    api.talkImpl = async () => ({ ok: null });
    await fireEvent.click(screen.getByTestId("composer-second"));
    await waitFor(() => expect(screen.queryByTestId("composer")).toBeNull());
    expect(api.talkCalls.at(-1)).toEqual(["reply", "PR_1", "T1", "Because."]);
    expect(screen.getByTestId("gh-thread").textContent).toContain("Because.");
    expect(api.draftCalls).toEqual([]);
  });

  it("unfolds a resolved thread to answer it", async () => {
    await start({ threads: [gh({ resolved: true })] });
    const t = (await screen.findByTestId("gh-thread")) as HTMLDetailsElement;
    expect(t.open).toBe(false);
    await fireEvent.click(screen.getByTestId("thread-reply"));
    expect(t.open).toBe(true);
    expect(t.contains(screen.getByTestId("composer"))).toBe(true);
  });

  it("resolves a thread and reopens it, or says why not", async () => {
    await start({ threads: [gh()] });
    api.talkImpl = async () => ({ error: "NotAllowed" });
    await fireEvent.click(await screen.findByTestId("thread-resolve"));
    await screen.findByText(/may not do this here/);
    api.talkImpl = async () => ({ ok: null });
    await fireEvent.click(screen.getByTestId("thread-resolve"));
    await screen.findByText("Resolved");
    expect(screen.queryByText(/may not do this here/)).toBeNull();
    await fireEvent.click(screen.getByTestId("thread-resolve"));
    await waitFor(() => expect(screen.queryByText("Resolved")).toBeNull());
    expect(api.talkCalls.map((c) => c[3])).toEqual([true, true, false]);
  });

  it("keeps a note private and out of the review until it is made a comment", async () => {
    await start({});
    await press("c");
    await write("Ask Bob");
    await fireEvent.click(screen.getByTestId("composer-second"));
    const note = await screen.findByTestId("draft");
    expect(note.dataset.private).toBe("true");
    await press("r");
    expect((screen.getByTestId("submit") as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByTestId("finish-open"));
    await fireEvent.click(screen.getByTestId("toggle-private"));
    await waitFor(() => expect(screen.getByTestId("draft").dataset.private).toBe("false"));
    expect(api.draftCalls.at(-1)).toEqual(["private", "PR_1", 101, false]);
  });

  it("saves a comment as a reply and puts it in another", async () => {
    await start({});
    await press("f");
    await write("Please add a test.");
    await fireEvent.click(screen.getByTestId("open-replies"));
    await fireEvent.click(screen.getByTestId("keep-reply"));
    await write("");
    await fireEvent.click(screen.getByTitle("Please add a test."));
    expect((screen.getByRole("textbox", { name: /^Comment on/ }) as HTMLTextAreaElement).value).toBe("Please add a test.");
    expect(screen.queryByTestId("saved-replies")).toBeNull();
  });
});

describe("reading order and moved code (U71, U72)", () => {
  const names = () => screen.getAllByTestId("review-file").map((e) => e.dataset.path);

  it("lists what the change is about first and folds generated files", async () => {
    const files = [F("Cargo.lock", { kind: "generated", rank: 3 }), F("a.test.ts", { kind: "test", rank: 2 }), F("lib/c.ts", { rank: 1 }), F("z.ts", { rank: 0 })];
    await open(review({ files }));
    expect(names()).toEqual(["lib/c.ts", "a.test.ts", "Cargo.lock", "z.ts"]);
    await fireEvent.click(screen.getByTestId("order-reading"));
    expect(names()).toEqual(["z.ts", "lib/c.ts", "a.test.ts"]);
    // The keys follow it, and the last group opens when it is reached.
    await fireEvent.click(screen.getAllByTestId("review-file")[0]);
    for (const _ of [1, 2, 3]) await press("j");
    expect(screen.getByTestId("review-path").textContent).toBe("Cargo.lock");
    expect(names()).toContain("Cargo.lock");
    await press("o");
    expect(names()[0]).toBe("lib/c.ts");
  });

  it("marks a block that only moved and goes to its other end", async () => {
    api.moved = [{ from: { path: "a.ts", line: 2 }, to: { path: "b.ts", line: 2 }, count: 1, reindented: true, in_place: false }];
    await open(review({ files: [F("a.ts"), F("b.ts")] }));
    await screen.findByText("Moved to b.ts:2, spacing changed");
    await fireEvent.click(screen.getByTestId("moved"));
    await screen.findByText("Moved from a.ts:2, spacing changed");
    expect(screen.getByTestId("review-path").textContent).toBe("b.ts");
  });

  it("says when only the spacing changed", async () => {
    api.moved = [{ from: { path: "a.ts", line: 2 }, to: { path: "a.ts", line: 2 }, count: 1, reindented: true, in_place: true }];
    await open(review({ files: [F("a.ts")] }));
    expect((await screen.findByTestId("moved")).textContent).toBe("Only the spacing changed");
  });
});

describe("messages of failing checks (U73)", () => {
  const C = (path: string, line: number, over = {}) => ({ check: "lint", url: null, failure: true, path, start: line, end: line, title: "", message: `bad ${path}`, ...over });

  it("shows them at their lines and goes from one to the next", async () => {
    api.ci = { head: "a".repeat(40), notes: [C("a.ts", 2), C("b.ts", 999), C("other.ts", 4)] };
    await open(review({ files: [F("a.ts"), F("b.ts")] }));
    const next = await screen.findByTestId("ci-next");
    expect(next.textContent).toContain("Failing checks: 2");
    await waitFor(() => expect(screen.getByText("bad a.ts").closest(".below")).not.toBeNull());
    expect(screen.getByTestId("ci-elsewhere").textContent).toContain("other.ts");
    await press("e");
    await press("e");
    // A line the file does not have: above the file instead.
    expect((await screen.findByText("bad b.ts")).closest(".notes")).not.toBeNull();
  });

  it("leaves out what was said about another commit", async () => {
    api.ci = { head: "b".repeat(40), notes: [C("a.ts", 2)] };
    await open(review({ files: [F("a.ts")] }));
    await screen.findByTestId("text-diff");
    expect(screen.queryByTestId("ci-next")).toBeNull();
  });
});

describe("looking beyond the diff (U74)", () => {
  it("finds a name in the repo, opens the file at the line and goes to the changes", async () => {
    api.found = { hits: [{ path: "far/away.ts", line: 3, text: "function rate()", defines: true }, { path: "b.ts", line: 2, text: "rate()", defines: false }], files: [], more: false };
    api.repoFileImpl = async (p) => ({ ok: { Text: p === "b.ts" ? "one\ntwo\n" : "a\nb\nfunction rate()\nd\n" } });
    await open(review({ files: [F("a.ts"), F("b.ts")] }));
    await press("g");
    await fireEvent.input(screen.getByLabelText("Find in the whole repo"), { target: { value: "rate" } });
    await fireEvent.click(screen.getByLabelText("Whole word"));
    const hits = await screen.findAllByTestId("find-hit");
    expect(api.findCalls.at(-1)).toEqual(["rate", true]);
    expect(hits[0].textContent).toContain("Defined here");
    await fireEvent.click(hits[0]);
    await waitFor(() => expect(screen.getByTestId("find-file").querySelector('[aria-current="true"]')?.textContent).toBe("3function rate()"));
    expect(screen.queryByTestId("find-in-diff")).toBeNull();
    await fireEvent.click(screen.getByTestId("find-back"));
    await fireEvent.click(screen.getAllByTestId("find-hit")[1]);
    await fireEvent.click(await screen.findByTestId("find-in-diff"));
    expect(screen.getByTestId("review-path").textContent).toBe("b.ts");
    // Escape closes the search first, not the review.
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(screen.queryByTestId("find-panel")).toBeNull();
    screen.getByTestId("review-view");
  });

  it("takes the whole name around a place in a line", () => {
    expect(wordAround("a.rate_of$x(1)", 5)).toBe("rate_of$x");
    expect(wordAround("naïve = 1", 0)).toBe("naïve");
    expect(wordAround("a + b", 2)).toBeNull();
  });
});

describe("feedback on my own PR (U75)", () => {
  const T = (id: string, path: string, over = {}) => ({ id, path, anchor: L(2), resolved: false, outdated: false, done: false, fresh: 0, notes: [{ author: "ann", body: `About ${id}`, at: "2026-12-01T00:00:00Z", url: null, whole: false, apply: null }], ...over });
  const mine = (over: Partial<ReviewData_Serialize> = {}) => review({ files: [F("a.ts"), F("b.ts")], own: true, threads: [T("T2", "b.ts"), T("T1", "a.ts"), T("T3", "gone.ts", { outdated: true, anchor: "File" }), T("T4", "a.ts", { resolved: true })], ...over });
  const list = (done: string) => screen.queryAllByTestId("feedback").filter((e) => e.dataset.done === done).map((e) => e.textContent);

  it("is a checklist in the order of the files, ticked off here only", async () => {
    await open(mine());
    await waitFor(() => expect(list("false")).toHaveLength(3));
    expect(list("false")[0]).toContain("About T1");
    expect(list("false")[2]).toContain("About T3");
    await press("j");
    expect(screen.getByTestId("review-path").textContent).toBe("a.ts");
    await press("j");
    await waitFor(() => expect(screen.getByTestId("review-path").textContent).toBe("b.ts"));
    // On a file the PR does not change any more: shown by itself.
    await press("j");
    expect(screen.getByTestId("gh-thread").textContent).toContain("About T3");
    await fireEvent.click(screen.getByLabelText("Done: a.ts:2", { selector: "input:not(:disabled)" }));
    expect(api.fixCalls).toEqual([["done", "PR_1", "T1", true]]);
    expect(list("false")).toHaveLength(2);
    expect(api.talkCalls).toEqual([]);
    await press("t");
    expect(screen.getAllByTestId("review-file")).toHaveLength(2);
  });

  it("puts a suggestion into the worktree, opening one first when there is none", async () => {
    api.full = [{ id: "T1", notes: [{ author: "ann", body: "Better:\n```suggestion\nx\n```", at: "2026-12-01T00:00:00Z", url: null, whole: true, apply: "C1" }] }];
    await open(mine({ threads: [T("T1", "a.ts")] }));
    await fireEvent.click(await screen.findByTestId("apply"));
    const offer = await screen.findByTestId("offer");
    api.applyImpl = async () => ({ ok: { path: "a.ts", line: 2 } });
    await fireEvent.click(offer);
    await screen.findByText(/Changed line 2 of a.ts in your worktree/);
    expect(api.openWorktreeCalls).toEqual(["PR_1"]);
    expect(api.fixCalls).toEqual([["apply", "PR_1", "C1"], ["apply", "PR_1", "C1"], ["done", "PR_1", "T1", true]]);
    await fireEvent.click(screen.getByTestId("thread-editor"));
    expect(api.fixCalls.at(-1)).toEqual(["editor", "PR_1", "a.ts", 2]);
  });

  it("is not there on the PRs of others", async () => {
    await open(mine({ own: false }));
    expect(screen.queryByTestId("pane-feedback")).toBeNull();
    expect(screen.queryByTestId("thread-editor")).toBeNull();
  });
});

describe("stacked PRs (U76)", () => {
  const S = (n: number, reviewed = false) => ({ node_id: `PR_${n}`, repo_id: 3, repo_full_name: "acme/web", number: n, title: `Part ${n}`, reviewed });

  it("goes through the stack in order, and offers the next one after a review", async () => {
    api.stack = [S(7, true), S(1), S(9)];
    api.openReviewImpl = async () => ({ ok: review() });
    const onpr = vi.fn();
    render(ReviewView, { api, pr, onpr, onclose: () => {} });
    const strip = await screen.findByTestId("stack");
    expect(strip.textContent).toContain("Reviewed: 1. #7");
    expect(strip.querySelector("[aria-current]")?.textContent).toContain("#1 Part 1");
    await screen.findByTestId("review-progress");
    await press("[");
    await press("]");
    expect(onpr.mock.calls.map((c) => c[0].number)).toEqual([7, 9]);
    expect(screen.queryByTestId("stack-next")).toBeNull();
    await press("r");
    await fireEvent.click(screen.getByText("Approve"));
    await fireEvent.click(screen.getByTestId("submit"));
    await fireEvent.click(await screen.findByTestId("stack-next"));
    expect(onpr).toHaveBeenLastCalledWith(S(9));
  });
});

describe("what the PR is for (U78, U79)", () => {
  const said = (over: object) => ({ id: "s1", author_login: "ann", body: "Fine by **me**", cut: false, at: "2026-12-01T10:00:00Z", review: "APPROVED", url: null, fresh: false, ...over });

  it("comes before the first file, and a key goes there and back", async () => {
    await open(review({ body: "Because of [the rates](https://example.com/r).", talk: { said: [said({})], more: false } }));
    const about = screen.getByTestId("about");
    expect(about.textContent).toContain("Because of the rates.");
    expect(about.querySelector("a")?.getAttribute("href")).toBe("https://example.com/r");
    expect(screen.getByTestId("said").textContent).toMatch(/ann\s*Approved/);
    await press("j");
    expect(at()).toBe("lib/c.ts");
    await press("j");
    await press("a");
    expect(screen.queryByTestId("review-path")).toBeNull();
    await press("a");
    expect(at()).toBe("a.ts");
  });

  it("stays out of the way once something was read, or when there is nothing to say", async () => {
    await open(review({ body: "Why", files: [F("a.ts", { viewed: true }), F("b.ts")] }));
    expect(at()).toBe("b.ts");
    cleanup();
    await open(review({ body: "<!-- Describe your change -->" }));
    expect(at()).toBe("lib/c.ts");
    await press("a");
    expect(screen.getByTestId("about").textContent).toContain("No description.");
    expect(screen.getByTestId("talk-none")).toBeTruthy();
  });

  it("folds a bot's report and says what is missing", async () => {
    await open(review({ body: "Why", more_threads: true, talk: { more: true, said: [said({ author_login: "cov[bot]", review: null, body: "| a |\n|---|\n".repeat(80) })] } }));
    expect(screen.getByText("Show the report").closest("details")!.open).toBe(false);
    expect(screen.getByTestId("talk-more")).toBeTruthy();
    expect(screen.getByTestId("threads-more")).toBeTruthy();
  });

  it("marks what I have not read, and takes a comment", async () => {
    api.talkCalls = [];
    await open(review({ body: "Why", files: [F("a.ts", { viewed: true }), F("b.ts")], talk: { more: false, said: [said({ id: "old" }), said({ id: "new", body: "And this?", at: "2026-12-02T10:00:00Z", review: null, fresh: true })] } }));
    expect(screen.getByTestId("about-new").textContent).toBe("1 new");
    expect(api.talkCalls).toEqual([]);
    await press("a");
    expect(screen.getAllByTestId("said-new")).toHaveLength(1);
    expect(screen.queryByTestId("about-new")).toBeNull();
    await fireEvent.click(screen.getByTestId("talk-comment"));
    await fireEvent.input(screen.getByLabelText("Your comment"), { target: { value: "Rebased." } });
    api.talkImpl = async () => ({ error: "Refused" });
    await fireEvent.click(screen.getByTestId("reply-send"));
    expect((await screen.findByRole("alert")).textContent).toContain("may be locked");
    api.talkImpl = async () => ({ ok: null });
    await fireEvent.click(screen.getByTestId("reply-send"));
    await waitFor(() => expect(screen.getAllByTestId("said")).toHaveLength(3));
    expect(screen.getAllByTestId("said")[2].textContent).toContain("Rebased.");
    await waitFor(() => expect(screen.getByTestId("talk-comment").textContent).toBe("Comment"));
    // Begun and left: the words wait.
    await fireEvent.click(screen.getByTestId("talk-comment"));
    await fireEvent.input(screen.getByLabelText("Your comment"), { target: { value: "One more" } });
    await fireEvent.keyDown(screen.getByLabelText("Your comment"), { key: "Escape" });
    expect(screen.getByTestId("talk-comment").textContent).toBe("Go on with your comment");
    expect(api.talkCalls).toEqual([["seen", pr.node_id, null, "2026-12-02T10:00:00Z"], ["comment", pr.node_id, "Rebased."], ["comment", pr.node_id, "Rebased."]]);
  });

  it("marks a thread with a new answer until its file was opened", async () => {
    api.talkCalls = [];
    const note = (at: string) => ({ author: "ann", body: "x", at, url: null, whole: true, apply: null });
    const thread = { id: "T1", path: "b.ts", anchor: "File" as const, resolved: true, outdated: false, done: false, fresh: 1, notes: [note("2026-12-01T10:00:00Z"), note("2026-12-02T10:00:00Z")] };
    await open(review({ files: [F("a.ts"), F("b.ts")], threads: [thread] }));
    expect(screen.getByTestId("file-new")).toBeTruthy();
    await press("j");
    expect(await screen.findByTestId("thread-new")).toBeTruthy();
    expect((screen.getByTestId("gh-thread") as HTMLDetailsElement).open).toBe(true);
    expect(screen.queryByTestId("file-new")).toBeNull();
    expect(api.talkCalls).toEqual([["seen", pr.node_id, "T1", "2026-12-02T10:00:00Z"]]);
  });
});

describe("comments an assistant staged (U82)", () => {
  const ready = async (data: ReviewData_Serialize) => {
    await open(data);
    await screen.findAllByTestId("draft");
  };
  const theirs = (over = {}) => draft({ id: 9, body: "Off by one", staged_by: "Helper", ...over });

  it("says who wrote it, and sends it only after I added it", async () => {
    await open(one({ drafts: [draft(), theirs(), theirs({ id: 10, path: "b.ts", body: "Unused" })] }));
    expect(screen.getByTestId("staged-next").textContent).toContain("To check: 2");
    expect((await screen.findAllByTestId("draft")).map((e) => e.dataset.staged)).toEqual(["false", "true"]);
    screen.getByText("From Helper, not checked");
    await press("r");
    await screen.findByText("1 comment");
    expect(screen.getByTestId("finish-unchecked").textContent).toContain("2 comments from an assistant are not checked");
    // From there straight to the first of them.
    await fireEvent.click(screen.getByText("Check now"));
    expect(screen.queryByTestId("finish")).toBeNull();
    await fireEvent.click(await screen.findByTestId("staged-add"));
    await waitFor(() => expect(screen.queryByTestId("staged-add")).toBeNull());
    expect(api.draftCalls).toEqual([["update", "PR_1", 9, "Off by one", false]]);
    await press("i");
    await waitFor(() => expect(at()).toBe("b.ts"));
    await press("r");
    await screen.findByText("2 comments");
    await fireEvent.click(screen.getByTestId("submit"));
    await screen.findByTestId("review-sent");
    // The one I did not check is still here, unsent.
    expect(screen.getByTestId("staged-next").textContent).toContain("To check: 1");
    expect(screen.getByText("Unused")).toBeTruthy();
  });

  it("counts as checked when I edit it or keep it to myself", async () => {
    await ready(one({ drafts: [theirs(), theirs({ id: 10, body: "Second" })] }));
    await fireEvent.click(screen.getAllByText("Edit")[0]);
    await type("Off by two");
    await fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(screen.getByTestId("staged-next").textContent).toContain("To check: 1"));
    await fireEvent.click(screen.getAllByTestId("toggle-private")[1]);
    await waitFor(() => expect(screen.queryByTestId("staged-next")).toBeNull());
    expect(api.draftCalls.map((c) => c[0])).toEqual(["update", "private"]);
  });

  describe("while the view is open", () => {
    beforeEach(() => void vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] }));
    afterEach(() => void vi.useRealTimers());
    const look = async () => {
      vi.advanceTimersByTime(4000);
      await new Promise((r) => setTimeout(r));
    };

    it("shows what comes in and drops what was taken back", async () => {
      await ready(one({ drafts: [draft()] }));
      const asked = vi.spyOn(api, "stagedNews");
      api.staged = { Now: [theirs()] };
      await look();
      await screen.findByText("Off by one");
      expect(asked).toHaveBeenCalledWith("PR_1", "a".repeat(40), []);
      api.staged = { Now: [] };
      await look();
      await waitFor(() => expect(screen.queryByText("Off by one")).toBeNull());
      expect(asked).toHaveBeenLastCalledWith("PR_1", "a".repeat(40), [9]);
      expect(screen.getAllByTestId("draft")).toHaveLength(1);
    });

    it("keeps the one I am editing, and offers newer commits without losing words", async () => {
      await ready(one({ drafts: [theirs()] }));
      await fireEvent.click(screen.getByText("Edit"));
      await type("My words");
      api.staged = { Now: [] };
      await look();
      expect((screen.getByPlaceholderText(/Write a comment/) as HTMLTextAreaElement).value).toBe("My words");
      api.staged = "Moved";
      await look();
      const show = (await screen.findByTestId("staged-later")).querySelector("button")!;
      expect(show.disabled).toBe(true);
      await fireEvent.click(screen.getByText("Save"));
      await waitFor(() => expect(show.disabled).toBe(false));
      await fireEvent.click(show);
      await waitFor(() => expect(screen.queryByTestId("staged-later")).toBeNull());
    });
  });
});
