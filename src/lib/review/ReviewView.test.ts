// U58 to U61: the review view on a mock api.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReviewData_Serialize } from "../bindings";
import { mockApi } from "../shell/mockApi";
import ReviewView from "./ReviewView.svelte";

const pr = { node_id: "PR_1", repo_id: 3, repo_full_name: "acme/web", number: 1, title: "Add billing" };
const F = (path: string, over = {}) => ({
  path, old_path: null, status: "modified", additions: 1, deletions: 1, old_blob: `${path}@1`, new_blob: `${path}@2`,
  binary: false, image: false, submodule: false, viewed: false, ...over,
});
const review = (over: Partial<ReviewData_Serialize> = {}): ReviewData_Serialize => ({
  head: "a".repeat(40), files: [F("a.ts"), F("b.ts"), F("lib/c.ts")], since: null, mark: null, offline: false, merged: false, ...over,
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
    await fireEvent.click(screen.getByTestId("review-mark"));
    await screen.findByTestId("review-marked");
    await fireEvent.click(screen.getByText("Undo"));
    await screen.findByTestId("review-mark");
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
});
