// U7 / S5 (#42): the org picker in jsdom, through App and the mock api.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { mockApi, type MockApi } from "../shell/mockApi";
import type { Org } from "../bindings";

const sw = (name: string) => screen.getByRole("switch", { name: `Sync ${name}` });
const checked = (name: string) => sw(name).getAttribute("aria-checked");

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

async function openPicker(api: MockApi) {
  const r = render(App, { api });
  await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThan(0));
  if (!screen.queryByRole("heading", { level: 1, name: "Pick your orgs" })) {
    await fireEvent.click(screen.getByRole("button", { name: /Choose orgs/ }));
  }
  await screen.findByRole("heading", { level: 1, name: "Pick your orgs" });
  return r;
}

const STORED: Org[] = [
  { login: "acme", enabled: true },
  { login: "lumen-labs", enabled: false },
  { login: "beta", enabled: false },
];

// --- U7 clause 1 (#42): lists list_orgs, toggles call set_org_enabled and persist ---
describe("U7 clause 1 (#42): picker lists and toggles stored orgs", () => {
  it("is reached from the sidebar Orgs section and lists list_orgs", async () => {
    const api = mockApi(undefined, [], STORED);
    await openPicker(api);
    await waitFor(() => expect(within(screen.getByTestId("org-list")).getAllByRole("switch")).toHaveLength(3));
    expect(checked("acme")).toBe("true");
    expect(checked("beta")).toBe("false");
    expect(screen.getByTestId("orgs-count").textContent).toBe("1 of 3 enabled");
    expect(api.calls.refreshOrgs).toBe(0); // the list was not empty
  });

  it("toggling calls set_org_enabled and the choice survives a reload", async () => {
    const api = mockApi(undefined, [], STORED);
    const first = await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("false"));
    await fireEvent.click(sw("beta"));
    await waitFor(() => expect(checked("beta")).toBe("true"));
    await fireEvent.click(sw("acme"));
    await waitFor(() => expect(checked("acme")).toBe("false"));
    expect(api.calls.setOrgEnabled).toEqual([
      ["beta", true],
      ["acme", false],
    ]);
    expect(api.db).toEqual([
      { login: "acme", enabled: false },
      { login: "lumen-labs", enabled: false },
      { login: "beta", enabled: true },
    ]);
    first.unmount();

    await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("true"));
    expect(checked("acme")).toBe("false");
    expect(checked("lumen-labs")).toBe("false");
  });

  it("the UI shows what the database says after a toggle, not its own guess", async () => {
    const api = mockApi(undefined, [], STORED);
    api.setOrgEnabledImpl = async () => ({ ok: null }); // accepted but nothing stored
    await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("false"));
    await fireEvent.click(sw("beta"));
    await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThanOrEqual(3));
    await waitFor(() => expect(checked("beta")).toBe("false"));
  });

  it("an empty stored list triggers refresh_orgs; new orgs arrive disabled", async () => {
    const api = mockApi(undefined, [], []);
    api.remoteOrgs = ["acme", "beta"];
    await openPicker(api);
    await waitFor(() => expect(api.calls.refreshOrgs).toBe(1));
    await waitFor(() => expect(checked("acme")).toBe("false"));
    expect(checked("beta")).toBe("false");
  });

  it("first run (no org enabled) opens the picker with the three-step stepper", async () => {
    const api = mockApi(undefined, [], [{ login: "acme", enabled: false }]);
    render(App, { api });
    await screen.findByRole("heading", { level: 1, name: "Pick your orgs" });
    const steps = within(screen.getByRole("list", { name: "Setup steps" })).getAllByRole("listitem");
    expect(steps.map((s) => s.dataset.step)).toEqual(["gh", "orgs", "sync"]);
    await waitFor(() => expect(steps.map((s) => s.dataset.state)).toEqual(["done", "current", "todo"]));
    expect(steps[0].textContent).toContain("Authenticated as tomh");
    await fireEvent.click(sw("acme"));
    await waitFor(() => expect(steps[1].dataset.state).toBe("done"));
    expect(steps[2].dataset.state).toBe("current");
    api.emitProgress({ org: "acme", done: 1, total: 1, prs: 2, failed: 0, error: null });
    await waitFor(() => expect(steps[2].textContent).toContain("Syncing 1/1"));
    await fireEvent.click(within(steps[2]).getByRole("button", { name: "Open status" }));
    expect(screen.getByRole("heading", { level: 1, name: "Sync & gh status" })).toBeTruthy();
  });

  it("a toggle is safe against double clicks", async () => {
    const api = mockApi(undefined, [], STORED);
    const d = deferred<{ ok: null }>();
    api.setOrgEnabledImpl = (login, enabled) => {
      api.db = api.db.map((o) => (o.login === login ? { ...o, enabled } : o));
      return d.promise;
    };
    await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("false"));
    const b = sw("beta");
    await fireEvent.click(b);
    await fireEvent.click(b);
    b.click();
    expect(api.calls.setOrgEnabled).toEqual([["beta", true]]);
    expect(b.hasAttribute("disabled")).toBe(true);
    expect(b.getAttribute("aria-checked")).toBe("true"); // optimistic
    d.resolve({ ok: null });
    await waitFor(() => expect(sw("beta").hasAttribute("disabled")).toBe(false));
    expect(checked("beta")).toBe("true");
  });

  it.each([
    ["typed code", async () => ({ error: "Database" as const }), "Couldn't enable beta: The local database couldn't be read or written. (Database)"],
    ["thrown error", async () => {
      throw new Error("SQLITE_BUSY at /home/tom/db");
    }, "Couldn't enable beta: Something went wrong. (Unknown)"],
  ])("a rejected toggle (%s) reverts and shows a plain message", async (_n, impl, text) => {
    const api = mockApi(undefined, [], STORED);
    api.setOrgEnabledImpl = impl as MockApi["setOrgEnabledImpl"];
    await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("false"));
    await fireEvent.click(sw("beta"));
    expect((await screen.findByTestId("orgs-msg")).textContent).toBe(text);
    expect(checked("beta")).toBe("false");
    expect(sw("beta").hasAttribute("disabled")).toBe(false);
    expect(document.body.textContent).not.toContain("SQLITE");
  });

  it("odd names render as plain text, never as markup", async () => {
    const api = mockApi(undefined, [], [
      { login: "<img src=x onerror=alert(1)>", enabled: false },
      { login: "Acme", enabled: true },
      { login: "acme", enabled: false },
    ]);
    await openPicker(api);
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(2));
    const list = screen.getByTestId("org-list");
    expect(list.querySelector("img")).toBeNull();
    expect(list.textContent).toContain("<img src=x onerror=alert(1)>");
  });

  it("renders 500 orgs", async () => {
    const many = Array.from({ length: 500 }, (_, i) => ({ login: `org-${i}`, enabled: i === 0 }));
    const api = mockApi(undefined, [], many);
    await openPicker(api);
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(500));
    expect(screen.getByTestId("orgs-count").textContent).toBe("1 of 500 enabled");
  });
});

// --- U7 clause 2 (#42): a failed refresh_orgs shows a code and keeps the list ---
describe("U7 clause 2 (#42): failed refresh keeps the cached list", () => {
  it.each([
    ["Network", "Couldn't refresh orgs: Couldn't reach GitHub. Check your connection. (Network)"],
    ["RateLimited", "Couldn't refresh orgs: GitHub's rate limit is used up. Try again after it resets. (RateLimited)"],
    ["NotAuthenticated", "Couldn't refresh orgs: gh isn't signed in. Run gh auth login, then try again. (NotAuthenticated)"],
    ["Unknown", "Couldn't refresh orgs: Something went wrong. (Unknown)"],
    ["stderr: HTTP 401 Bad credentials ghp_x", "Couldn't refresh orgs: Something went wrong. (Unknown)"],
  ])("%s", async (code, text) => {
    const api = mockApi(undefined, [], STORED);
    api.refreshOrgsImpl = async () => ({ error: code as "Network" });
    await openPicker(api);
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(3));
    await fireEvent.click(screen.getByRole("button", { name: "Refresh from GitHub" }));
    expect((await screen.findByTestId("orgs-msg")).textContent).toBe(text);
    expect(screen.getAllByRole("switch")).toHaveLength(3);
    expect(checked("acme")).toBe("true");
    expect(document.body.textContent).not.toContain("ghp_");
  });

  it("a thrown refresh keeps the list too", async () => {
    const api = mockApi(undefined, [], STORED);
    api.refreshOrgsImpl = async () => {
      throw new Error("boom");
    };
    await openPicker(api);
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(3));
    await fireEvent.click(screen.getByRole("button", { name: "Refresh from GitHub" }));
    expect((await screen.findByTestId("orgs-msg")).textContent).toBe("Couldn't refresh orgs: Something went wrong. (Unknown)");
    expect(screen.getAllByRole("switch")).toHaveLength(3);
  });

  it("a successful refresh adds new orgs disabled and keeps existing flags", async () => {
    const api = mockApi(undefined, [], STORED);
    api.remoteOrgs = ["acme", "newco"];
    await openPicker(api);
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(3));
    await fireEvent.click(screen.getByRole("button", { name: "Refresh from GitHub" }));
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(4));
    expect(checked("newco")).toBe("false");
    expect(checked("acme")).toBe("true");
    expect(screen.queryByTestId("orgs-msg")).toBeNull();
  });

  it("the refresh button is disabled while a refresh is in flight", async () => {
    const api = mockApi(undefined, [], STORED);
    const d = deferred<{ ok: Org[] }>();
    api.refreshOrgsImpl = () => d.promise;
    await openPicker(api);
    const btn = screen.getByRole("button", { name: "Refresh from GitHub" });
    await fireEvent.click(btn);
    await fireEvent.click(btn);
    expect(api.calls.refreshOrgs).toBe(1);
    expect(btn.hasAttribute("disabled")).toBe(true);
    d.resolve({ ok: STORED });
    await waitFor(() => expect(btn.hasAttribute("disabled")).toBe(false));
  });

  it("a failed empty-list refresh shows the code and an empty state", async () => {
    const api = mockApi(undefined, [], []);
    api.refreshOrgsImpl = async () => ({ error: "Forbidden" });
    await openPicker(api);
    expect((await screen.findByTestId("orgs-msg")).textContent).toBe("Couldn't refresh orgs: GitHub refused the request. (Forbidden)");
    await waitFor(() =>
      expect(screen.getByTestId("orgs-empty").textContent?.trim()).toBe("No orgs stored. Refresh from GitHub to fetch yours."),
    );
  });
});

// --- U7 clause 3 (#42): Refresh is disabled with a hint while no org is enabled ---
describe("U7 clause 3 (#42): sync Refresh needs an enabled org", () => {
  async function openStatus(api: MockApi) {
    render(App, { api });
    await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThan(0));
    await fireEvent.click(screen.getByRole("button", { name: "Open sync and gh status" }));
    await screen.findByRole("heading", { level: 1, name: "Sync & gh status" });
  }

  it("is disabled with a hint pointing to the picker", async () => {
    const api = mockApi(undefined, [], [{ login: "acme", enabled: false }]);
    await openStatus(api);
    const btn = screen.getByRole("button", { name: "Refresh" });
    await waitFor(() => expect(btn.hasAttribute("disabled")).toBe(true));
    expect(screen.getByTestId("pick-hint").textContent).toContain("No org is enabled, so there is nothing to sync.");
    expect(btn.getAttribute("aria-describedby")).toBe("pick-hint");
    await fireEvent.click(btn);
    btn.click();
    expect(api.calls.refresh).toBe(0);
    await fireEvent.click(screen.getByRole("button", { name: "Pick orgs" }));
    expect(screen.getByRole("heading", { level: 1, name: "Pick your orgs" })).toBeTruthy();
  });

  it("an empty stored list also disables it", async () => {
    const api = mockApi(undefined, [], []);
    await openStatus(api);
    await waitFor(() => expect(screen.getByRole("button", { name: "Refresh" }).hasAttribute("disabled")).toBe(true));
  });

  it("enabling an org in the picker enables Refresh", async () => {
    const api = mockApi(undefined, [], [{ login: "acme", enabled: false }]);
    await openPicker(api);
    await waitFor(() => expect(checked("acme")).toBe("false"));
    await fireEvent.click(sw("acme"));
    await waitFor(() => expect(checked("acme")).toBe("true"));
    await fireEvent.click(screen.getByRole("button", { name: "Open sync and gh status" }));
    const btn = await screen.findByRole("button", { name: "Refresh" });
    expect(btn.hasAttribute("disabled")).toBe(false);
    expect(screen.queryByTestId("pick-hint")).toBeNull();
    await fireEvent.click(btn);
    await waitFor(() => expect(api.calls.refresh).toBe(1));
  });

  it("an unknown org list (list_orgs failed) leaves the decision to the backend", async () => {
    const api = mockApi();
    api.listOrgsImpl = async () => ({ error: "Database" });
    await openStatus(api);
    expect(screen.getByRole("button", { name: "Refresh" }).hasAttribute("disabled")).toBe(false);
    expect(screen.queryByTestId("pick-hint")).toBeNull();
  });
});
