// The floating panel sits under its anchor, flips above it when the window has
// no room below, and stays inside the window.
import { render, screen, waitFor } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import Popover from "./Popover.svelte";

const body = createRawSnippet(() => ({ render: () => "<p>panel</p>" }));

function anchorAt(r: { left: number; top: number; right: number; bottom: number }) {
  const a = document.createElement("button");
  document.body.appendChild(a);
  a.getBoundingClientRect = () => ({ ...r, x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top, toJSON: () => ({}) });
  return a;
}

function sized(w: number, h: number) {
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(w);
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(h);
}

afterEach(() => vi.restoreAllMocks());

describe("Popover placement", () => {
  it("opens under the anchor, right-aligned, when there is room", async () => {
    sized(200, 100);
    vi.stubGlobal("innerHeight", 800);
    vi.stubGlobal("innerWidth", 1000);
    render(Popover, { props: { anchor: anchorAt({ left: 700, top: 100, right: 760, bottom: 130 }), label: "Pick", onclose: () => {}, children: body } });
    const pop = screen.getByRole("dialog", { name: "Pick" });
    await waitFor(() => expect(pop.style.top).toBe("136px"));
    expect(pop.style.left).toBe("560px");
  });

  it("flips above the anchor when the window has no room below", async () => {
    sized(200, 240);
    vi.stubGlobal("innerHeight", 800);
    vi.stubGlobal("innerWidth", 1000);
    render(Popover, { props: { anchor: anchorAt({ left: 700, top: 560, right: 760, bottom: 590 }), label: "Pick", onclose: () => {}, children: body } });
    const pop = screen.getByRole("dialog", { name: "Pick" });
    await waitFor(() => expect(pop.style.top).toBe("314px"));
  });

  it("stays inside the window's left and bottom edges when neither side has room", async () => {
    sized(300, 240);
    vi.stubGlobal("innerHeight", 300);
    vi.stubGlobal("innerWidth", 1000);
    render(Popover, { props: { anchor: anchorAt({ left: 0, top: 100, right: 40, bottom: 130 }), label: "Pick", onclose: () => {}, children: body } });
    const pop = screen.getByRole("dialog", { name: "Pick" });
    await waitFor(() => expect(pop.style.top).toBe("52px"));
    expect(pop.style.left).toBe("8px");
  });
});
