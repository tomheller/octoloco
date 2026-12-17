// U7 / S5 (#42): the org picker in jsdom, through App and the mock api.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { FIRST_RUN_KEY } from "../onboarding/firstRun";

// These tests cover the picker itself; the first-run wizard is covered in onboarding/.
beforeEach(() => localStorage.setItem(FIRST_RUN_KEY, "1"));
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
  { login: "acme", enabled: true, personal: false },
  { login: "lumen-labs", enabled: false, personal: false },
  { login: "beta", enabled: false, personal: false },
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
      { login: "acme", enabled: false, personal: false },
      { login: "lumen-labs", enabled: false, personal: false },
      { login: "beta", enabled: true, personal: false },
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
    const api = mockApi(undefined, [], [{ login: "acme", enabled: false, personal: false }]);
    render(App, { api });
    await screen.findByRole("heading", { level: 1, name: "Pick your orgs" });
    const steps = within(screen.getByRole("list", { name: "Setup steps" })).getAllByRole("listitem");
    expect(steps.map((s) => s.dataset.step)).toEqual(["gh", "orgs", "sync"]);
    await waitFor(() => expect(steps.map((s) => s.dataset.state)).toEqual(["done", "current", "todo"]));
    expect(steps[0].textContent).toContain("Authenticated as tosca");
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
      { login: "<img src=x onerror=alert(1)>", enabled: false, personal: false },
      { login: "Acme", enabled: true, personal: false },
      { login: "acme", enabled: false, personal: false },
    ]);
    await openPicker(api);
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(2));
    const list = screen.getByTestId("org-list");
    expect(list.querySelector("img")).toBeNull();
    expect(list.textContent).toContain("<img src=x onerror=alert(1)>");
  });

  it("renders 500 orgs", async () => {
    const many = Array.from({ length: 500 }, (_, i) => ({ login: `org-${i}`, enabled: i === 0, personal: false }));
    const api = mockApi(undefined, [], many);
    await openPicker(api);
    await waitFor(() => expect(screen.getAllByRole("switch")).toHaveLength(500));
    expect(screen.getByTestId("orgs-count").textContent).toBe("1 of 500 enabled");
  });
});

// --- U7 clause 3 (#42): first-run sync step over the whole app: todo, current, done, attention ---
describe("U7 clause 3 (#42): first-run sync step over the whole app", () => {
  type OrgRes = { org: string; ok: boolean; prs: number; error: null | "Forbidden" };
  const okOrg = (org: string): OrgRes => ({ org, ok: true, prs: 1, error: null });
  const badOrg = (org: string): OrgRes => ({ org, ok: false, prs: 0, error: "Forbidden" });
  const doneEvent = (orgs: OrgRes[], over: Record<string, unknown> = {}) => ({
    ok: orgs.every((o) => o.ok),
    started_at: "2026-11-18T14:59:00Z",
    finished_at: "2026-11-18T15:00:00Z",
    error: null,
    orgs,
    ...over,
  });
  const progress = (org: string, done: number, total: number) => ({ org, done, total, prs: 1, failed: 0, error: null });
  const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);

  async function picker(orgs: Org[]) {
    const api = mockApi(undefined, [], orgs);
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThan(0));
    if (orgs.some((o) => o.enabled)) await fireEvent.click(screen.getByRole("button", { name: /Choose orgs/ }));
    await screen.findByRole("heading", { level: 1, name: "Pick your orgs" });
    const step3 = () => within(screen.getByRole("list", { name: "Setup steps" })).getAllByRole("listitem")[2];
    await waitFor(() => expect(step3()).toBeTruthy());
    const toggle = async (login: string, want: "true" | "false") => {
      await fireEvent.click(sw(login));
      await waitFor(() => expect(checked(login)).toBe(want));
      await waitFor(() => expect(sw(login).hasAttribute("disabled")).toBe(false));
    };
    return { api, step3, toggle };
  }

  it("no org enabled: todo, even after the routine empty-org ok run", async () => {
    const { api, step3 } = await picker([{ login: "acme", enabled: false, personal: false }]);
    expect(step3().dataset.state).toBe("todo");
    api.emitDone(doneEvent([]));
    await new Promise((r) => setTimeout(r, 10));
    expect(step3().dataset.state).toBe("todo");
    expect(step3().textContent).toContain("Waiting for an enabled org");
  });

  it("(a) empty-org ok run, then enabling the first org: current and waiting, no warning", async () => {
    const { api, step3, toggle } = await picker([{ login: "acme", enabled: false, personal: false }]);
    api.emitDone(doneEvent([]));
    await toggle("acme", "true");
    await waitFor(() => expect(step3().dataset.state).toBe("current"));
    expect(step3().textContent).toContain("Waiting for first sync");
    expect(step3().textContent).not.toContain("needs attention");
    expect(step3().textContent).not.toContain("Synced");
  });

  it("enable, sync runs, step done", async () => {
    const { api, step3, toggle } = await picker([{ login: "acme", enabled: false, personal: false }]);
    await toggle("acme", "true");
    api.emitProgress(progress("acme", 1, 1));
    await waitFor(() => expect(step3().textContent).toContain("Syncing 1/1"));
    expect(step3().dataset.state).toBe("current");
    api.emitDone(doneEvent([okOrg("acme")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    expect(step3().textContent).toContain("Step 3 · done");
    expect(step3().textContent).toContain("Synced at 15:00");
  });

  it("(b) a run covered A; disabling A and enabling B is not done", async () => {
    const { api, step3, toggle } = await picker([
      { login: "acme", enabled: true, personal: false },
      { login: "beta", enabled: false, personal: false },
    ]);
    api.emitDone(doneEvent([okOrg("acme")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    await toggle("acme", "false");
    await toggle("beta", "true");
    await waitFor(() => expect(step3().dataset.state).toBe("current"));
    expect(step3().textContent).toContain("Waiting for first sync");
    api.emitDone(doneEvent([okOrg("beta")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
  });

  it("enabling an org while a run is in flight: that run only partly covers, so current until a full run", async () => {
    const { api, step3, toggle } = await picker([
      { login: "acme", enabled: true, personal: false },
      { login: "beta", enabled: false, personal: false },
    ]);
    api.emitProgress(progress("acme", 0, 1));
    await toggle("beta", "true");
    api.emitDone(doneEvent([okOrg("acme")])); // partial coverage: acme only
    await waitFor(() => expect(step3().textContent).toContain("Waiting for first sync"));
    expect(step3().dataset.state).toBe("current");
    api.emitDone(doneEvent([okOrg("acme"), okOrg("beta")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
  });

  it("disabling the last org after the first sync goes back to todo", async () => {
    const { api, step3, toggle } = await picker([{ login: "acme", enabled: true, personal: false }]);
    api.emitDone(doneEvent([okOrg("acme")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    await toggle("acme", "false");
    await waitFor(() => expect(step3().dataset.state).toBe("todo"));
    expect(step3().textContent).toContain("Waiting for an enabled org");
  });

  it("a failed run needs attention; a later ok run is done", async () => {
    const { api, step3 } = await picker([{ login: "acme", enabled: true, personal: false }]);
    api.emitDone(doneEvent([okOrg("acme")], { ok: false, error: "Database" }));
    await waitFor(() => expect(step3().dataset.state).toBe("attention"));
    expect(step3().textContent).toContain("Step 3 · needs attention");
    expect(step3().textContent).toContain("Sync failed at 15:00 (Database)");
    api.emitProgress(progress("acme", 1, 1));
    await waitFor(() => expect(step3().dataset.state).toBe("current"));
    api.emitDone(doneEvent([okOrg("acme")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
  });

  it("a failed enabled org needs attention; once that org is disabled it is ignored", async () => {
    const { api, step3, toggle } = await picker([
      { login: "acme", enabled: true, personal: false },
      { login: "beta", enabled: true, personal: false },
    ]);
    api.emitDone(doneEvent([okOrg("acme"), badOrg("beta")]));
    await waitFor(() => expect(step3().dataset.state).toBe("attention"));
    await toggle("beta", "false");
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
  });

  it("empty-org run with a run-level error, then enabling the first org: current, says the run failed (#54 clause 3)", async () => {
    const { api, step3, toggle } = await picker([{ login: "acme", enabled: false, personal: false }]);
    api.emitDone(doneEvent([], { ok: false, error: "Database" }));
    await new Promise((r) => setTimeout(r, 10));
    expect(step3().dataset.state).toBe("todo");
    await toggle("acme", "true");
    await waitFor(() => expect(step3().dataset.state).toBe("current"));
    expect(step3().textContent).toContain("Last sync failed at 15:00 (Database); no enabled org synced yet");
    expect(step3().textContent).not.toContain("Waiting for first sync");
    expect(step3().textContent).not.toContain("needs attention");
  });

  it("#54 clause 1: an unexplained ok:false run needs attention and never reads Synced", async () => {
    const { api, step3 } = await picker([{ login: "acme", enabled: true, personal: false }]);
    api.emitDone(doneEvent([okOrg("acme")], { ok: false }));
    await waitFor(() => expect(step3().dataset.state).toBe("attention"));
    expect(step3().textContent).toContain("Sync failed at 15:00");
    expect(step3().textContent).not.toContain("Synced");
  });

  it("#54 clause 2: once a failed org is disabled, the done step does not name its failure", async () => {
    const { api, step3, toggle } = await picker([
      { login: "acme", enabled: true, personal: false },
      { login: "beta", enabled: true, personal: false },
    ]);
    api.emitDone(doneEvent([okOrg("acme"), badOrg("beta")]));
    await waitFor(() => expect(step3().dataset.state).toBe("attention"));
    expect(step3().textContent).not.toContain("Synced");
    await toggle("beta", "false");
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    expect(step3().textContent).toContain("Synced at 15:00");
    expect(step3().textContent).not.toMatch(/failed/);
  });

  it("done stays done while a later run is in flight", async () => {
    const { api, step3 } = await picker([
      { login: "acme", enabled: true, personal: false },
      { login: "beta", enabled: true, personal: false },
    ]);
    api.emitDone(doneEvent([okOrg("acme"), okOrg("beta")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    api.emitProgress(progress("acme", 1, 2));
    await new Promise((r) => setTimeout(r, 10));
    expect(step3().dataset.state).toBe("done");
    expect(step3().textContent).toContain("Synced at 15:00");
    expect(step3().textContent).not.toContain("Syncing");
    api.emitDone(doneEvent([okOrg("acme"), okOrg("beta")]));
    await new Promise((r) => setTimeout(r, 10));
    expect(step3().dataset.state).toBe("done");
  });

  it("done, then a later finished run that fails an enabled org: attention", async () => {
    const { api, step3 } = await picker([{ login: "acme", enabled: true, personal: false }]);
    api.emitDone(doneEvent([okOrg("acme")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    api.emitProgress(progress("acme", 1, 1));
    api.emitDone(doneEvent([badOrg("acme")]));
    await waitFor(() => expect(step3().dataset.state).toBe("attention"));
    expect(step3().textContent).toContain("needs attention");
  });

  it("done, then a later run-level failure that covered no enabled org keeps step 3 current, not attention", async () => {
    const { api, step3 } = await picker([{ login: "acme", enabled: true, personal: false }]);
    api.emitDone(doneEvent([okOrg("acme")]));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    api.emitDone(doneEvent([], { ok: false, error: "Database" }));
    await waitFor(() => expect(step3().dataset.state).toBe("current"));
  });

  it("a stalled run needs attention", async () => {
    const api = mockApi(undefined, [], [{ login: "acme", enabled: true, personal: false }]);
    let now = Date.UTC(2026, 10, 18, 15, 0);
    render(App, { api, formatTime: utc, clock: () => now, staleMs: 1000, tickMs: 10 });
    await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThan(0));
    await fireEvent.click(screen.getByRole("button", { name: /Choose orgs/ }));
    const step3 = () => within(screen.getByRole("list", { name: "Setup steps" })).getAllByRole("listitem")[2];
    api.emitProgress(progress("acme", 0, 1));
    await waitFor(() => expect(step3().dataset.state).toBe("current"));
    now += 1000;
    await waitFor(() => expect(step3().dataset.state).toBe("attention"));
  });
});

// --- U7 clause 1 (#42): close toggles never flash an old state from a stale re-read ---
describe("U7 clause 1 (#42): re-reads after toggles", () => {
  it("a re-read landing while another toggle is pending keeps that toggle's choice", async () => {
    const api = mockApi(undefined, [], STORED);
    await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("false"));
    const slow = deferred<{ ok: null }>();
    api.setOrgEnabledImpl = async (login, enabled) => {
      if (login === "lumen-labs") {
        await slow.promise; // the database is written only when this resolves
      }
      api.db = api.db.map((o) => (o.login === login ? { ...o, enabled } : o));
      return { ok: null };
    };
    await fireEvent.click(sw("lumen-labs")); // slow
    await fireEvent.click(sw("beta")); // fast: its re-read sees lumen-labs still off
    await waitFor(() => expect(api.db.find((o) => o.login === "beta")?.enabled).toBe(true));
    const reads = api.calls.listOrgs;
    await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThanOrEqual(reads));
    await new Promise((r) => setTimeout(r, 20));
    expect(checked("lumen-labs")).toBe("true");
    expect(checked("beta")).toBe("true");
    slow.resolve({ ok: null });
    await waitFor(() => expect(sw("lumen-labs").hasAttribute("disabled")).toBe(false));
    expect(checked("lumen-labs")).toBe("true");
    expect(checked("beta")).toBe("true");
  });

  it("a Refresh from GitHub landing during a pending toggle keeps the toggle's choice", async () => {
    const api = mockApi(undefined, [], STORED);
    await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("false"));
    const slow = deferred<{ ok: null }>();
    api.setOrgEnabledImpl = async (login, enabled) => {
      await slow.promise;
      api.db = api.db.map((o) => (o.login === login ? { ...o, enabled } : o));
      return { ok: null };
    };
    await fireEvent.click(sw("beta"));
    await fireEvent.click(screen.getByRole("button", { name: "Refresh from GitHub" }));
    await waitFor(() => expect(api.calls.refreshOrgs).toBe(1));
    await waitFor(() => expect(screen.getByRole("button", { name: "Refresh from GitHub" }).hasAttribute("disabled")).toBe(false));
    expect(checked("beta")).toBe("true");
    slow.resolve({ ok: null });
    await waitFor(() => expect(sw("beta").hasAttribute("disabled")).toBe(false));
    expect(checked("beta")).toBe("true");
  });

  it("an older re-read arriving after a newer one is ignored", async () => {
    const api = mockApi(undefined, [], STORED);
    await openPicker(api);
    await waitFor(() => expect(checked("beta")).toBe("false"));
    const firstRead = deferred<{ ok: Org[] }>();
    let n = 0;
    api.listOrgsImpl = async () => {
      n++;
      if (n === 1) return firstRead.promise; // the first toggle's re-read is slow
      return { ok: api.db.map((o) => ({ ...o })) };
    };
    await fireEvent.click(sw("beta"));
    await waitFor(() => expect(n).toBe(1));
    await fireEvent.click(sw("lumen-labs"));
    await waitFor(() => expect(n).toBe(2));
    await waitFor(() => expect(sw("lumen-labs").hasAttribute("disabled")).toBe(false));
    expect(checked("lumen-labs")).toBe("true");
    // The stale snapshot from before either write lands last.
    firstRead.resolve({ ok: STORED.map((o) => ({ ...o })) });
    await waitFor(() => expect(sw("beta").hasAttribute("disabled")).toBe(false));
    await new Promise((r) => setTimeout(r, 20));
    expect(checked("beta")).toBe("true");
    expect(checked("lumen-labs")).toBe("true");
  });
});

// --- U7 clause 1 (#42): a failed refresh_orgs shows a code and keeps the list ---
describe("U7 clause 1 (#42): failed refresh keeps the cached list", () => {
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

// --- U7 clause 2 (#42): Refresh is disabled with a hint while no org is enabled ---
describe("U7 clause 2 (#42): sync Refresh needs an enabled org", () => {
  async function openStatus(api: MockApi) {
    render(App, { api });
    await waitFor(() => expect(api.calls.listOrgs).toBeGreaterThan(0));
    await fireEvent.click(screen.getByRole("button", { name: "Open sync and gh status" }));
    await screen.findByRole("heading", { level: 1, name: "Sync & gh status" });
  }

  it("is disabled with a hint pointing to the picker", async () => {
    const api = mockApi(undefined, [], [{ login: "acme", enabled: false, personal: false }]);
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
    const api = mockApi(undefined, [], [{ login: "acme", enabled: false, personal: false }]);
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

// --- U7 clause 2 (#56): first-run stepper through the detail phase ---
describe("U7 clause 2 (#56): first-run stepper keeps per-org text through the detail phase", () => {
  const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
  const doneEvent = (over: Record<string, unknown> = {}) => ({
    ok: true,
    started_at: "2026-11-18T14:59:00Z",
    finished_at: "2026-11-18T15:00:00Z",
    error: null,
    orgs: [{ org: "acme", ok: true, prs: 1, error: null }],
    ...over,
  });

  async function stepper() {
    const api = mockApi(undefined, [], [{ login: "acme", enabled: false, personal: false }]);
    render(App, { api, formatTime: utc });
    await screen.findByRole("heading", { level: 1, name: "Pick your orgs" });
    const step3 = () => within(screen.getByRole("list", { name: "Setup steps" })).getAllByRole("listitem")[2];
    await fireEvent.click(sw("acme"));
    await waitFor(() => expect(checked("acme")).toBe("true"));
    return { api, step3 };
  }

  it("clause 2: Detail batches never change the stepper's Syncing n/N (no unnamed org counted)", async () => {
    const { api, step3 } = await stepper();
    api.emitProgress({ phase: "Discovery", org: "acme", done: 1, total: 1, prs: 1, failed: 0, error: null });
    await waitFor(() => expect(step3().textContent).toContain("Syncing 1/1"));
    api.emitProgress({ phase: "Detail", org: "", done: 1, total: 4, prs: 5, failed: 0, error: null });
    api.emitProgress({ phase: "Detail", org: "", done: 2, total: 4, prs: 5, failed: 0, error: null });
    await new Promise((r) => setTimeout(r, 10));
    expect(step3().textContent).toContain("Syncing 1/1");
    expect(step3().textContent).not.toContain("unnamed");
    expect(step3().dataset.state).toBe("current");
    api.emitDone(doneEvent({ detail_prs: 9, detail_error: null }));
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    expect(step3().textContent).toContain("Synced at 15:00");
  });

  it("clause 2: an old payload run (no phase) shows the same stepper text as before", async () => {
    const { api, step3 } = await stepper();
    api.emitProgress({ org: "acme", done: 1, total: 1, prs: 1, failed: 0, error: null });
    await waitFor(() => expect(step3().textContent).toContain("Syncing 1/1"));
    api.emitDone(doneEvent());
    await waitFor(() => expect(step3().dataset.state).toBe("done"));
    expect(step3().textContent).toContain("Synced at 15:00");
  });

  it("labels the personal namespace (User scope) and lists it first", async () => {
    const api = mockApi(undefined, [], [
      { login: "acme", enabled: false, personal: false },
      { login: "zed", enabled: false, personal: true },
    ]);
    await openPicker(api);
    const list = await screen.findByTestId("org-list");
    const items = Array.from(list.querySelectorAll("li"));
    expect(items[0].textContent).toContain("zed");
    expect(items[0].textContent).toContain("(User scope)");
    expect(items[1].textContent).not.toContain("User scope");
  });
});
