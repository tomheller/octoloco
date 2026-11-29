import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import Sidebar from "./Sidebar.svelte";
import { mockApi } from "./mockApi";

const gh = { label: "gh · alice · authenticated", tone: "ok" as const };

describe("U1 sidebar bucket navigation", () => {
  it.each([
    ["Pinned", "Pinned"],
    ["Waiting", "Waiting"],
    ["Done", "Done"],
  ] as const)("navigates to %s and marks it as the current page", async (label, view) => {
    const onNavigate = vi.fn();
    const { rerender } = render(Sidebar, { gh, view: "inbox", onNavigate });

    fireEvent.click(screen.getByRole("link", { name: label }));
    expect(onNavigate).toHaveBeenCalledWith(view);

    await rerender({ gh, view, onNavigate });
    expect(screen.getByRole("link", { name: label }).getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("link", { name: "Inbox" }).getAttribute("aria-current")).toBeNull();
  });

  it("keeps Inbox, organization picker and status navigation working", () => {
    const onNavigate = vi.fn();
    render(Sidebar, { gh, view: "Pinned", onNavigate });

    fireEvent.click(screen.getByRole("link", { name: "Inbox" }));
    fireEvent.click(screen.getByRole("button", { name: /Choose orgs/ }));
    fireEvent.click(screen.getByRole("button", { name: "Open sync and gh status" }));

    expect(onNavigate.mock.calls).toEqual([["inbox"], ["orgs"], ["status"]]);
  });

  it("leaves the Snoozed design entry inert because no Snoozed bucket API exists", () => {
    const onNavigate = vi.fn();
    render(Sidebar, { gh, view: "inbox", onNavigate });

    fireEvent.click(screen.getByRole("link", { name: "Snoozed" }));
    expect(onNavigate).not.toHaveBeenCalled();
  });
});

describe("U17 settings entry", () => {
  it("navigates to settings and exposes the current state", async () => {
    const onNavigate = vi.fn();
    const { rerender } = render(Sidebar, { gh, view: "inbox", onNavigate });
    fireEvent.click(screen.getByRole("link", { name: /Settings/ }));
    expect(onNavigate).toHaveBeenCalledWith("settings");
    await rerender({ gh, view: "settings", onNavigate });
    expect(screen.getByRole("link", { name: /Settings/ }).getAttribute("aria-current")).toBe("page");
  });
});

describe("U27 (#183): saved filters in the sidebar", () => {
  const JSON_A = '{"v":1,"name":"mine","filters":{"repo":["acme/api"]}}';
  const JSON_B = '{"v":1,"name":"ci","filters":{"reason":["CI_FAILING"]}}';
  const seeded = () => {
    const api = mockApi();
    api.savedFilters = [
      { id: 1, name: "mine", query_json: JSON_A },
      { id: 2, name: "ci", query_json: JSON_B },
    ];
    return api;
  };

  it("U27 clause 1 (#183): lists each saved filter from list_saved_filters", async () => {
    const api = seeded();
    render(Sidebar, { gh, savedApi: api });
    expect(await screen.findByRole("button", { name: "mine" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "ci" })).toBeTruthy();
    expect(api.calls.listSavedFilters).toBe(1);
  });

  it("U27 clause 1 (#183): shows an empty state when nothing is saved", async () => {
    render(Sidebar, { gh, savedApi: mockApi() });
    expect(await screen.findByText("No saved filters")).toBeTruthy();
  });

  it("U27 clause 2 (#183): clicking a saved filter calls applySavedFilter with its query", async () => {
    const applySavedFilter = vi.fn();
    render(Sidebar, { gh, savedApi: seeded(), applySavedFilter });
    await fireEvent.click(await screen.findByRole("button", { name: "ci" }));
    expect(applySavedFilter).toHaveBeenCalledTimes(1);
    expect(applySavedFilter).toHaveBeenCalledWith(JSON_B);
  });

  it("U27 clause 3 (#183): saving calls save_saved_filter with the name and current query, then lists it", async () => {
    const api = mockApi();
    const currentQuery = vi.fn((name: string) => `{"v":1,"name":"${name}","filters":{}}`);
    render(Sidebar, { gh, savedApi: api, currentQuery });
    await fireEvent.click(await screen.findByRole("button", { name: /Save current filter/ }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Saved filter name" }), { target: { value: "  urgent " } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.calls.saveSavedFilter).toEqual([["urgent", '{"v":1,"name":"urgent","filters":{}}']]));
    expect(currentQuery).toHaveBeenCalledWith("urgent");
    expect(await screen.findByRole("button", { name: "urgent" })).toBeTruthy();
    expect(api.savedFilters.map((r) => r.name)).toEqual(["urgent"]);
  });

  it("U27 clause 3 (#183): refuses to save without an active chip or a name, calling no command", async () => {
    const api = mockApi();
    render(Sidebar, { gh, savedApi: api, currentQuery: () => null });
    await fireEvent.click(await screen.findByRole("button", { name: /Save current filter/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/name/);
    await fireEvent.input(screen.getByRole("textbox", { name: "Saved filter name" }), { target: { value: "x" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/chip/);
    expect(api.calls.saveSavedFilter).toEqual([]);
  });

  it("U27 clause 3 (#183): deleting calls remove_saved_filter with its id and drops it from the list", async () => {
    const api = seeded();
    render(Sidebar, { gh, savedApi: api });
    await fireEvent.click(await screen.findByRole("button", { name: "Delete saved filter mine" }));
    await waitFor(() => expect(api.calls.removeSavedFilter).toEqual([1]));
    await waitFor(() => expect(screen.queryByRole("button", { name: "mine" })).toBeNull());
    expect(screen.getByRole("button", { name: "ci" })).toBeTruthy();
    expect(api.savedFilters.map((r) => r.id)).toEqual([2]);
  });

  it("U27 clause 1 (#183): shows a code-based message when a command fails", async () => {
    const api = mockApi();
    api.savedFilterImpl = async () => ({ error: "Database" });
    render(Sidebar, { gh, savedApi: api });
    expect((await screen.findByRole("alert")).textContent).toMatch(/could not be read or written/);
  });
});
