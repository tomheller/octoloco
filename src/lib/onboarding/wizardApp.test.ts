// U7: the wizard is mounted in the app on a clean launch.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { GH_OK, mockApi } from "../shell/mockApi";
import { FIRST_RUN_KEY } from "./firstRun";

const scanClones = async () => ({ matched: 2, unmatched: 1 });
const cleanApi = () => mockApi({ ok: GH_OK }, [], [{ login: "acme", enabled: false, personal: false }]);
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

beforeEach(() => localStorage.removeItem(FIRST_RUN_KEY));

describe("U7: wizard in the app", () => {
  it("a clean launch shows the wizard first, at the gh step", async () => {
    render(App, { api: cleanApi(), scanClones });
    const body = await screen.findByTestId("wizard-body");
    expect(body.dataset.step).toBe("gh");
    expect(screen.queryByTestId("detail-slot")).toBeNull();
  });

  it("finishing shows the inbox, and a later launch skips the wizard", async () => {
    const api = cleanApi();
    const { unmount } = render(App, { api, scanClones });
    await screen.findByTestId("wizard");
    await waitFor(() => expect((screen.getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(false));
    await click("Next");
    await fireEvent.click(screen.getByRole("checkbox", { name: /acme/ }));
    await waitFor(() => expect((screen.getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(false));
    await click("Next");
    await click("Scan clone folders");
    expect((await screen.findByTestId("clone-folder")).textContent).toContain("2 repos matched");
    await click("Next");
    await click("Start sync");
    api.emitDone({ ok: true, started_at: "2026-12-04T10:00:00Z", finished_at: "2026-12-04T10:01:00Z", orgs: [{ login: "acme", ok: true }] } as never);
    await waitFor(() => expect((screen.getByRole("button", { name: "Finish" }) as HTMLButtonElement).disabled).toBe(false));
    await click("Finish");
    await waitFor(() => expect(screen.queryByTestId("wizard")).toBeNull());
    expect(screen.getByTestId("detail-slot")).toBeTruthy();
    expect(localStorage.getItem(FIRST_RUN_KEY)).toBe("1");
    unmount();

    render(App, { api: cleanApi(), scanClones });
    await waitFor(() => expect(screen.getByTestId("detail-slot")).toBeTruthy());
    expect(screen.queryByTestId("wizard")).toBeNull();
  });
});
