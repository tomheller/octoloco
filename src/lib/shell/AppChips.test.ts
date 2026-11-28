// U26: the running app shows the search filter chips above the inbox list,
// and removing a pill updates the query.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { mockApi } from "./mockApi";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);

describe("U26: filter chips in the running app", () => {
  it("renders filter chips above the inbox list when a query is active", async () => {
    render(App, { api: mockApi(), formatTime: utc });
    await waitFor(() => expect(document.querySelector('[data-testid="inbox-zero"], [data-testid="section-header"]')).toBeTruthy());

    // "/" opens search; typing a chip makes a pill.
    await fireEvent.keyDown(window, { key: "/" });
    const input = await screen.findByTestId("search-input");
    await fireEvent.input(input, { target: { value: "repo:acme/api fix" } });

    const chips = await screen.findByTestId("filter-chips");
    const pills = screen.getAllByTestId("filter-pill");
    expect(pills.map((p) => p.getAttribute("data-id"))).toEqual(["repo:acme/api"]);

    const list = document.querySelector('[data-testid="inbox-zero"], [data-testid="section-header"]') as Element;
    expect(chips.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("removing a pill in the running app updates the query", async () => {
    render(App, { api: mockApi(), formatTime: utc });
    await waitFor(() => expect(document.querySelector('[data-testid="inbox-zero"], [data-testid="section-header"]')).toBeTruthy());

    await fireEvent.keyDown(window, { key: "/" });
    const input = (await screen.findByTestId("search-input")) as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "repo:acme/api fix" } });
    expect(screen.getAllByTestId("filter-pill")).toHaveLength(1);

    await fireEvent.click(screen.getByTestId("filter-pill-remove"));

    expect(screen.queryAllByTestId("filter-pill")).toHaveLength(0);
    expect((screen.getByTestId("search-input") as HTMLInputElement).value).toBe("fix");
  });
});
