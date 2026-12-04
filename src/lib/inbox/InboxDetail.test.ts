// U22: stack context in the detail pane, mounted from the inbox's cached PRs.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { InboxRow_Serialize } from "../bindings";
import { createKeymap } from "../keyboard/keymap";
import { mockApi } from "../shell/mockApi";
import { inboxRow, prDetail, prSummary } from "./fixtures";
import Inbox from "./Inbox.svelte";
import InboxDetail from "./InboxDetail.svelte";
import { createInboxScreen } from "./screen";

const NOW = Date.parse("2026-11-18T13:00:00Z");

const rows: Record<string, InboxRow_Serialize> = {
  PR_P: inboxRow({ node_id: "PR_P", number: 1, title: "Parent PR", repo_full_name: "acme/app" }),
  PR_C: inboxRow({ node_id: "PR_C", number: 2, title: "Child PR", repo_full_name: "acme/app" }),
};
const summaries: Record<string, ReturnType<typeof prSummary>> = {
  PR_P: prSummary({ node_id: "PR_P", number: 1, title: "Parent PR", repo_full_name: "acme/app", head_ref: "feat-a", base_ref: "main" }),
  PR_C: prSummary({ node_id: "PR_C", number: 2, title: "Child PR", repo_full_name: "acme/app", head_ref: "feat-b", base_ref: "feat-a" }),
};
const load = vi.fn(async (id: string) => ({ ok: prDetail({ summary: summaries[id] }) }));

describe("U22: stack context in the detail pane", () => {
  it("clause 1: a PR based on another cached PR's head shows the parent", async () => {
    render(InboxDetail, { row: rows.PR_C, load, siblings: [rows.PR_P, rows.PR_C] });
    const stack = await screen.findByLabelText("Stack");
    expect(stack.textContent).toContain("Parent PR");
    expect(screen.getByRole("button", { name: /Parent PR/ })).toBeTruthy();
  });

  it("clause 1: no cached parent, no stack section", async () => {
    render(InboxDetail, { row: rows.PR_C, load, siblings: [rows.PR_C] });
    await waitFor(() => expect(screen.getByTestId("detail-slot").dataset.detail).toBe("loaded"));
    expect(screen.queryByLabelText("Stack")).toBeNull();
  });

  it("clause 2: activating the parent selects it in the inbox", async () => {
    const api = mockApi();
    api.inbox = { rows: { NeedsMe: [rows.PR_P, rows.PR_C] }, tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0 } };
    const store = createInboxScreen(api);
    await store.refresh();
    const km = createKeymap({ platform: "other" });
    const opened: string[] = [];
    render(Inbox, { inbox: store.state, keymap: km, now: NOW, viewportHeight: 600, loadDetail: load, onopen: (id: string) => opened.push(id) });
    const child = screen.getAllByRole("option").find((o) => o.textContent?.includes("Child PR"))!;
    await fireEvent.click(child);
    await fireEvent.click(await screen.findByRole("button", { name: /Parent PR/ }));
    expect(opened).toEqual(["PR_C", "PR_P"]);
    const selected = screen.getAllByRole("option").filter((o) => o.getAttribute("aria-selected") === "true");
    expect(selected.map((o) => o.textContent).join(" ")).toContain("Parent PR");
    expect(screen.getByTestId("detail-slot").dataset.id).toBe("PR_P");
    km.dispose();
  });
});
