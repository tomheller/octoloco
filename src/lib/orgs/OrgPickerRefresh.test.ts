// R4 clause 3 (item 115): the org picker renders from list_orgs, starts
// refresh_orgs without waiting on gh, and re-reads list_orgs on
// orgs://refreshed.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { FIRST_RUN_KEY } from "../onboarding/firstRun";

// These tests cover the picker itself; the first-run wizard is covered in onboarding/.
beforeEach(() => localStorage.setItem(FIRST_RUN_KEY, "1"));
import App from "../../App.svelte";
import type { Org } from "../bindings";
import { mockApi, type MockApi } from "../shell/mockApi";

const STORED: Org[] = [
  { login: "acme", enabled: true, personal: false },
  { login: "beta", enabled: false, personal: false },
];

async function openPicker(api: MockApi) {
  render(App, { api });
  await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThan(0));
  if (!screen.queryByRole("heading", { level: 1, name: "Pick your orgs" })) {
    await fireEvent.click(screen.getByRole("button", { name: /Choose orgs/ }));
  }
  await screen.findByRole("heading", { level: 1, name: "Pick your orgs" });
}

const logins = () =>
  within(screen.getByTestId("org-list"))
    .getAllByRole("switch")
    .map((s) => s.getAttribute("aria-label"));

describe("R4 clause 3 (item 115): OrgPicker renders stored orgs and refreshes in the background", () => {
  it("renders list_orgs at once while the background fetch has not finished", async () => {
    const api = mockApi(undefined, [], STORED);
    api.autoOrgsRefreshed = false;
    await openPicker(api);
    await waitFor(() => expect(logins()).toEqual(["Sync acme", "Sync beta"]));
    await fireEvent.click(screen.getByRole("button", { name: "Refresh from GitHub" }));
    expect(api.calls.refreshOrgs).toBe(1);
    // The command answered with the stored orgs; gh is still working.
    expect(logins()).toEqual(["Sync acme", "Sync beta"]);
    const btn = screen.getByRole("button", { name: "Refreshing…" });
    expect(btn.hasAttribute("disabled")).toBe(true);
  });

  it("an empty stored list starts refresh_orgs without waiting on it to finish loading", async () => {
    const api = mockApi(undefined, [], []);
    api.autoOrgsRefreshed = false;
    await openPicker(api);
    await waitFor(() => expect(api.calls.refreshOrgs).toBe(1));
    expect(screen.getByTestId("orgs-empty").textContent?.trim()).toBe("Loading orgs…");
  });

  it("orgs://refreshed re-reads list_orgs and shows what was stored", async () => {
    const api = mockApi(undefined, [], STORED);
    api.autoOrgsRefreshed = false;
    await openPicker(api);
    await fireEvent.click(screen.getByRole("button", { name: "Refresh from GitHub" }));
    const reads = api.calls.listOrgs;
    // The background fetch stores a new org, disabled, then announces it.
    api.db.push({ login: "gamma", enabled: false, personal: false });
    api.emitOrgsRefreshed({ ok: true, error: null });
    await waitFor(() => expect(logins()).toEqual(["Sync acme", "Sync beta", "Sync gamma"]));
    expect(api.calls.listOrgs).toBeGreaterThan(reads);
    expect(screen.getByRole("button", { name: "Refresh from GitHub" }).hasAttribute("disabled")).toBe(false);
    expect(screen.queryByTestId("orgs-msg")).toBeNull();
  });

  it("a failed background refresh shows its typed code and keeps the stored list", async () => {
    const api = mockApi(undefined, [], STORED);
    api.autoOrgsRefreshed = false;
    await openPicker(api);
    await fireEvent.click(screen.getByRole("button", { name: "Refresh from GitHub" }));
    api.emitOrgsRefreshed({ ok: false, error: "Forbidden" });
    expect((await screen.findByTestId("orgs-msg")).textContent).toBe(
      "Couldn't refresh orgs: GitHub refused the request. (Forbidden)",
    );
    expect(logins()).toEqual(["Sync acme", "Sync beta"]);
    expect(screen.getByRole("button", { name: "Refresh from GitHub" }).hasAttribute("disabled")).toBe(false);
  });

  it("orgs://refreshed after the picker closes still updates the sidebar's stored list", async () => {
    const api = mockApi(undefined, [], STORED);
    render(App, { api });
    await waitFor(() => expect(api.calls.listOrgs).toBe(1));
    api.db.push({ login: "gamma", enabled: false, personal: false });
    api.emitOrgsRefreshed({ ok: true, error: null });
    await waitFor(() => expect(api.calls.listOrgs).toBe(2));
  });
});
