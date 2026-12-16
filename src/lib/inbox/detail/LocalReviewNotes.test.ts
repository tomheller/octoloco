// D9 (#131): private notes and checklist values load, edit and survive PR selection changes.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { ChecklistEntry, DetailError, InboxRow_Serialize, PrDetailView_Serialize } from "../../bindings";
import type { Result } from "../../api";
import InboxDetail from "../InboxDetail.svelte";
import { inboxRow, prDetail } from "../fixtures";

type DetailResult = Result<PrDetailView_Serialize, DetailError>;
type NoteResult = { ok: string | null } | { error: "BadPrId" | "InvalidNote" | "InvalidChecklist" | "Database" | "Unknown" };
type ChecklistResult = { ok: ChecklistEntry[] } | { error: "BadPrId" | "InvalidNote" | "InvalidChecklist" | "Database" | "Unknown" };

const row = (node_id: string): InboxRow_Serialize => inboxRow({ node_id, title: `Row ${node_id}` });

function setup(initialRow = row("PR_A")) {
  const notes = new Map<string, string>([["PR_A", "Check the migration plan"]]);
  const checklists = new Map<string, ChecklistEntry[]>([
    ["PR_A", [{ label: "Read the diff", checked: false }]],
  ]);
  const load = vi.fn(async (id: string): Promise<DetailResult> => {
    const detail = prDetail();
    return { ok: { ...detail, summary: { ...detail.summary, node_id: id, title: `Stored ${id}` } } };
  });
  const loadNote = vi.fn(async (id: string): Promise<NoteResult> => ({ ok: notes.get(id) ?? null }));
  const saveNote = vi.fn(async (id: string, body: string): Promise<{ ok: null }> => {
    if (body === "") notes.delete(id);
    else notes.set(id, body);
    return { ok: null };
  });
  const loadChecklist = vi.fn(async (id: string): Promise<ChecklistResult> => ({
    ok: (checklists.get(id) ?? []).map((item) => ({ ...item })),
  }));
  const saveChecklist = vi.fn(async (id: string, items: ChecklistEntry[]): Promise<{ ok: null }> => {
    checklists.set(id, items.map((item) => ({ ...item })));
    return { ok: null };
  });
  const rendered = render(InboxDetail, {
    row: initialRow,
    load,
    loadNote,
    saveNote,
    loadChecklist,
    saveChecklist,
  });
  return { ...rendered, notes, checklists, load, loadNote, saveNote, loadChecklist, saveChecklist };
}

async function waitForPrivateReview() {
  await waitFor(() => expect(screen.getByTestId("detail-section-private-review")).toBeTruthy());
  await waitFor(() => expect(screen.queryByTestId("local-review-loading")).toBeNull());
}

describe("D9 (#131): private PR notes and checklist", () => {
  it("loads typed values, edits both, and restores saved values after switching PRs", async () => {
    const r = setup();
    await waitForPrivateReview();
    expect((screen.getByLabelText("Private PR note") as HTMLTextAreaElement).value).toBe("Check the migration plan");
    expect((within(screen.getByTestId("private-checklist")).getByLabelText("Checklist item 1") as HTMLInputElement).value).toBe("Read the diff");

    await fireEvent.input(screen.getByLabelText("Private PR note"), { target: { value: "Review the new migration" } });
    await fireEvent.input(screen.getByLabelText("Checklist item 1"), { target: { value: "Review the diff" } });
    await fireEvent.click(screen.getByLabelText("Complete Review the diff"));
    await fireEvent.click(screen.getByTestId("save-private-note"));
    await fireEvent.click(screen.getByTestId("save-private-checklist"));
    await waitFor(() => expect(r.notes.get("PR_A")).toBe("Review the new migration"));
    await waitFor(() => expect(r.checklists.get("PR_A")).toEqual([{ label: "Review the diff", checked: true }]));

    await r.rerender({
      row: row("PR_B"),
      load: r.load,
      loadNote: r.loadNote,
      saveNote: r.saveNote,
      loadChecklist: r.loadChecklist,
      saveChecklist: r.saveChecklist,
    });
    await waitForPrivateReview();
    expect((screen.getByLabelText("Private PR note") as HTMLTextAreaElement).value).toBe("");
    expect(screen.getByTestId("private-checklist-empty")).toBeTruthy();

    await r.rerender({
      row: row("PR_A"),
      load: r.load,
      loadNote: r.loadNote,
      saveNote: r.saveNote,
      loadChecklist: r.loadChecklist,
      saveChecklist: r.saveChecklist,
    });
    await waitForPrivateReview();
    expect((screen.getByLabelText("Private PR note") as HTMLTextAreaElement).value).toBe("Review the new migration");
    expect((screen.getByLabelText("Checklist item 1") as HTMLInputElement).value).toBe("Review the diff");
    expect((screen.getByLabelText("Complete Review the diff") as HTMLInputElement).checked).toBe(true);
    expect(r.loadNote.mock.calls.map(([id]) => id)).toEqual(["PR_A", "PR_B", "PR_A"]);
  });

  it("supports saving an empty note and an empty checklist", async () => {
    const r = setup();
    await waitForPrivateReview();
    await fireEvent.input(screen.getByLabelText("Private PR note"), { target: { value: "" } });
    await fireEvent.click(screen.getByTestId("save-private-note"));
    await fireEvent.click(screen.getByLabelText("Remove Read the diff"));
    await fireEvent.click(screen.getByTestId("save-private-checklist"));
    await waitFor(() => expect(r.notes.has("PR_A")).toBe(false));
    await waitFor(() => expect(r.checklists.get("PR_A")).toEqual([]));
    expect(screen.getByTestId("private-checklist-empty")).toBeTruthy();
    expect(r.saveNote).toHaveBeenCalledWith("PR_A", "");
    expect(r.saveChecklist).toHaveBeenCalledWith("PR_A", []);
  });
});

describe("private notes: unsaved marker", () => {
  it("says so while the note differs from the saved one, and not after saving", async () => {
    setup();
    await waitForPrivateReview();
    expect(screen.queryByTestId("note-unsaved")).toBeNull();
    await fireEvent.input(screen.getByLabelText("Private PR note"), { target: { value: "changed" } });
    expect(screen.getByTestId("note-unsaved").textContent).toBe("Unsaved changes");
    await fireEvent.click(screen.getByTestId("save-private-note"));
    await waitFor(() => expect(screen.queryByTestId("note-unsaved")).toBeNull());
  });
});
