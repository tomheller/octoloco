import { fireEvent, render, screen } from "@testing-library/svelte";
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
  const seeded = () => {
    const api = mockApi();
    api.savedFilters = [
      { id: 1, name: "mine", query_json: '{"v":1,"name":"mine","filters":{"repo":["acme/api"]}}' },
      { id: 2, name: "ci", query_json: '{"v":1,"name":"ci","filters":{"reason":["CI_FAILING"]}}' },
    ];
    return api;
  };

  it("U27 clause 1 (#183): lists each saved filter from list_saved_filters", async () => {
    const api = seeded();
    render(Sidebar, { gh, savedApi: api });
    const group = await screen.findByRole("group", { name: "Saved filters" });
    expect(await screen.findByText("mine")).toBeTruthy();
    expect(screen.getByText("ci")).toBeTruthy();
    expect(group.textContent).not.toMatch(/No saved filters/);
    expect(api.calls.listSavedFilters).toBe(1);
  });

  it("U27 clause 2 (#183): shows an empty state when nothing is saved", async () => {
    const api = mockApi();
    render(Sidebar, { gh, savedApi: api });
    expect(await screen.findByText("No saved filters")).toBeTruthy();
    expect(api.calls.listSavedFilters).toBe(1);
  });

  it("U27 clause 1 (#183): a failed list shows a code-free message, not an empty list", async () => {
    const api = mockApi();
    api.listSavedFiltersImpl = async () => ({ error: "Database" });
    render(Sidebar, { gh, savedApi: api });
    expect((await screen.findByRole("alert")).textContent).toBe("Saved filters could not be read.");
    expect(screen.queryByText("No saved filters")).toBeNull();
  });

  it("U27 (#183): without savedApi the group is hidden", () => {
    render(Sidebar, { gh });
    expect(screen.queryByRole("group", { name: "Saved filters" })).toBeNull();
  });
});
