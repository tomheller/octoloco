// U9 part 9 (item 124): the Files changed section, and the detail pane
// showing all five U9 sections in order.
import { render, screen, waitFor, within, fireEvent } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { PrDetailView_Serialize, PrFile } from "../../bindings";
import { createViewedStore } from "../../stores/viewed";
import InboxDetail from "../InboxDetail.svelte";
import { inboxRow, prDetail } from "../fixtures";
import FilesChanged from "./FilesChanged.svelte";
import { filesInsights, filesView, hiddenNote, isTestPath, riskKind, statusWord } from "./files";

function file(path: string, additions: number, deletions: number, status = "modified"): PrFile {
  return { path, additions, deletions, status };
}

const FILES: PrFile[] = [
  file("src/app.ts", 12, 3),
  file("docs/new guide.md", 40, 0, "added"),
  file("old/legacy.ts", 0, 88, "removed"),
  file("src/moved.ts", 1, 1, "renamed"),
];

async function pane(over: Partial<PrDetailView_Serialize> = {}) {
  const load = vi.fn(async () => ({ ok: prDetail({ files: FILES, files_total: 4, files_truncated: false, ...over }) }));
  render(InboxDetail, { row: inboxRow({ node_id: "PR_D" }), viewed: createViewedStore({ now: () => 0 }), load, open: vi.fn() });
  await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
  await fireEvent.click(screen.getByRole("tab", { name: /Files changed/ }));
  return screen.getByTestId("detail-section-files");
}

// --- clause 1: path, +additions, -deletions ---
describe("U9 clause 1 (item 124): Files changed lists each file with path and line counts", () => {
  it("one row per stored file, in stored order, under a Files changed heading", async () => {
    const section = await pane();
    expect(within(section).getByRole("heading").textContent).toBe("Files changed");
    const rows = within(section).getAllByTestId("file");
    expect(rows.map((r) => within(r).getByTestId("file-path").textContent)).toEqual([
      "src/app.ts",
      "docs/new guide.md",
      "old/legacy.ts",
      "src/moved.ts",
    ]);
    expect(rows.map((r) => within(r).getByTestId("file-additions").textContent)).toEqual(["+12", "+40", "+0", "+1"]);
    expect(rows.map((r) => within(r).getByTestId("file-deletions").textContent)).toEqual(["−3", "−0", "−88", "−1"]);
  });

  it("added, removed and renamed files carry a status word; modified ones do not", async () => {
    const section = await pane();
    const words = within(section)
      .getAllByTestId("file")
      .map((r) => within(r).queryByTestId("file-status")?.textContent ?? null);
    expect(words).toEqual([null, "added", "removed", "renamed"]);
    expect(statusWord("Changed")).toBeNull();
    expect(statusWord(" COPIED ")).toBe("copied");
  });

  it("the tally counts files and sums the lines", async () => {
    const section = await pane();
    expect(within(section).getByTestId("detail-files-tally").textContent?.replace(/\s+/g, " ").trim()).toBe(
      "4 files, +53 −92",
    );
  });

  it("odd paths render as text, never as markup", async () => {
    const section = await pane({ files: [file("<img src=x onerror=alert(1)>.ts", 1, 0)], files_total: 1 });
    expect(within(section).getByTestId("file-path").textContent).toBe("<img src=x onerror=alert(1)>.ts");
    expect(section.querySelector("img")).toBeNull();
  });
});

// --- clause 2: truncated list says how many are not shown ---
describe("U9 clause 2 (item 124): a truncated list says how many files are not shown", () => {
  it("files_total minus the stored count", async () => {
    const section = await pane({ files_total: 310, files_truncated: true });
    const note = within(section).getByTestId("detail-files-hidden");
    expect(note.textContent).toBe("306 more files not shown.");
    expect(note.dataset.hidden).toBe("306");
    expect(within(section).getAllByTestId("file")).toHaveLength(4);
  });

  it("one hidden file is singular", () => {
    expect(hiddenNote(filesView(FILES, 5, true))).toBe("1 more file not shown.");
  });

  it("a total above the stored count counts as truncated even without the flag", () => {
    const v = filesView(FILES, 10, false);
    expect([v.truncated, v.hidden]).toEqual([true, 6]);
  });

  it("truncated with an unknown total still says more are not shown", () => {
    const v = filesView(FILES, null, true);
    expect(v.hidden).toBeNull();
    expect(hiddenNote(v)).toBe("More files changed than are shown.");
  });

  it("a whole list shows no note", async () => {
    const section = await pane();
    expect(within(section).queryByTestId("detail-files-hidden")).toBeNull();
    expect(hiddenNote(filesView(FILES, null, false))).toBeNull();
  });
});

// --- clause 3: empty state, and all five sections ---
describe("U9 clause 3 (item 124): empty state and the five detail sections", () => {
  it("a PR with no stored files says so", async () => {
    const section = await pane({ files: [], files_total: null, files_truncated: false });
    expect(within(section).getByTestId("detail-files-empty").textContent).toBe(
      "No changed files stored for this pull request.",
    );
    expect(within(section).queryByTestId("detail-files")).toBeNull();
  });

  it("no stored files but a known total says how many are not shown instead", () => {
    render(FilesChanged, { files: [], total: 7, truncated: true });
    expect(screen.getByTestId("detail-files-hidden").textContent).toBe("7 more files not shown.");
    expect(screen.queryByTestId("detail-files-empty")).toBeNull();
  });

  it("the loaded pane shows the PR detail sections in order", async () => {
    await pane();
    const slot = screen.getByTestId("detail-slot");
    const sections = [...slot.querySelectorAll<HTMLElement>("[data-testid^='detail-section-']")];
    const heads = sections.map((s) => [s.dataset.testid, s.querySelector("h3")?.textContent]);
    expect(heads).toEqual([
      ["detail-section-overview", "Overview"],
      ["detail-section-private-review", "Private notes & checklist"],
      ["detail-section-activity", "Activity timeline"],
      ["detail-section-talk", "Conversation"],
      ["detail-section-threads", "Review threads"],
      ["detail-section-checks", "Checks"],
      ["detail-section-files", "Files changed"],
      ["detail-section-reviewers", "Reviewers"],
    ]);
  });
});

describe("worth a closer look", () => {
  it("riskKind names the kind from the path alone", () => {
    expect(riskKind("db/migrations/0004_add.sql")).toBe("migration");
    expect(riskKind("src-tauri/migrations/0001_init.sql")).toBe("migration");
    expect(riskKind("pnpm-lock.yaml")).toBe("dependencies");
    expect(riskKind("crates/x/Cargo.toml")).toBe("dependencies");
    expect(riskKind(".github/workflows/ci.yml")).toBe("ci");
    expect(riskKind("src/auth/session.ts")).toBe("security");
    expect(riskKind(".env.production")).toBe("security");
    expect(riskKind("deploy/Dockerfile")).toBe("infra");
    expect(riskKind("src/lib/viewModel.ts")).toBeNull();
    expect(riskKind("")).toBeNull();
  });

  it("isTestPath knows test directories and test file names", () => {
    expect(isTestPath("src/lib/a.test.ts")).toBe(true);
    expect(isTestPath("tests/e2e/login.rs")).toBe(true);
    expect(isTestPath("pkg/test_thing.py")).toBe(true);
    expect(isTestPath("src/lib/a.ts")).toBe(false);
  });

  it("filesInsights groups risks in a fixed order and flags source without tests", () => {
    const i = filesInsights([file("src/a.ts", 1, 0), file("db/migrations/1.sql", 1, 0), file("package.json", 1, 0)]);
    expect(i.risks.map((r) => r.kind)).toEqual(["migration", "dependencies"]);
    expect(i.noTests).toBe(true);
    expect(filesInsights([file("src/a.ts", 1, 0), file("src/a.test.ts", 1, 0)]).noTests).toBe(false);
    expect(filesInsights([file("README.md", 1, 0)]).noTests).toBe(false);
    expect(filesInsights(null)).toEqual({ risks: [], noTests: false });
  });

  it("the Files tab shows a flag for each risk kind and the no-tests note", async () => {
    const section = await pane({ files: [file("src/a.ts", 1, 0), file("db/migrations/1.sql", 2, 0)], files_total: 2 });
    const risk = within(section).getByTestId("files-risk");
    expect(risk.dataset.kind).toBe("migration");
    expect(risk.textContent).toBe("Database migrations (1)");
    expect(within(section).getByTestId("files-no-tests")).toBeTruthy();
  });

  it("no flags for a plain change that includes its test", async () => {
    const section = await pane({ files: [file("src/a.ts", 1, 0), file("src/a.test.ts", 2, 0)], files_total: 2 });
    expect(within(section).queryByTestId("detail-files-flags")).toBeNull();
  });
});
