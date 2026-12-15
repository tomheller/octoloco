// The search key and the title-bar search work on every screen.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { mockApi } from "./mockApi";

describe("search on every screen", () => {
  it("/ on Repos focuses the repo filter", async () => {
    render(App, { api: mockApi() });
    await fireEvent.click(await screen.findByRole("link", { name: /Repos/ }));
    await screen.findByLabelText("Filter repos");
    await fireEvent.keyDown(window, { key: "/" });
    await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("Filter repos")));
  });

  it("/ on Settings goes to the inbox and opens its search", async () => {
    render(App, { api: mockApi() });
    await fireEvent.click(await screen.findByRole("link", { name: /Settings/ }));
    await screen.findByTestId("settings");
    await fireEvent.keyDown(window, { key: "/" });
    await waitFor(() => expect(screen.queryByTestId("settings")).toBeNull());
    await waitFor(() => expect(document.activeElement?.getAttribute("type")).toBe("search"));
  });

  it("the title-bar search opens it from another screen too", async () => {
    render(App, { api: mockApi() });
    await fireEvent.click(await screen.findByRole("link", { name: /Settings/ }));
    await screen.findByTestId("settings");
    await fireEvent.click(screen.getByTestId("search-button"));
    await waitFor(() => expect(screen.queryByTestId("settings")).toBeNull());
    await waitFor(() => expect(document.activeElement?.getAttribute("type")).toBe("search"));
  });
});
