import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import Sidebar from "./Sidebar.svelte";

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
