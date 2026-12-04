// U17 / S9 / U19 (#41): the status screen in jsdom, driven by the mock api.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import { GH_OK, mockApi, type MockApi } from "../shell/mockApi";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
const secs = (h: number, m: number) => Date.UTC(2026, 10, 18, h, m) / 1000;

async function openStatus(api: MockApi, props: Record<string, unknown> = {}) {
  render(App, { api, formatTime: utc, ...props });
  await waitFor(() => expect(api.calls.checkGh).toBe(1));
  await fireEvent.click(screen.getByRole("button", { name: "Open sync and gh status" }));
  return screen.getByRole("heading", { level: 1, name: "Sync & gh status" });
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

// --- U17 clause 1 (#41): gh panel facts and distinct states ---
describe("U17 clause 1 (#41): gh panel on screen", () => {
  it("is reached from the sidebar gh status entry and back via Inbox", async () => {
    const api = mockApi();
    await openStatus(api);
    expect(screen.getByTestId("gh-status").getAttribute("aria-current")).toBe("page");
    await fireEvent.click(screen.getByRole("link", { name: /^Inbox/ }));
    expect(screen.queryByRole("heading", { name: "Sync & gh status" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Inbox" })).toBeTruthy();
  });

  it("shows installed, authenticated, user, scopes and per-resource rate limits", async () => {
    const api = mockApi({
      ok: {
        ...GH_OK,
        rate_limits: [
          { resource: "core", remaining: 4812, limit: 5000, reset: secs(14, 52) },
          { resource: "graphql", remaining: 0, limit: 5000, reset: secs(15, 5) },
        ],
      },
    });
    await openStatus(api);
    await waitFor(() => expect(screen.getByTestId("gh-title").textContent).toBe("Authenticated as tosca"));
    expect(screen.getByTestId("gh-panel").dataset.state).toBe("ok");
    expect(screen.getByTestId("gh-installed").textContent).toBe("yes");
    expect(screen.getByTestId("gh-authenticated").textContent).toBe("yes");
    expect(screen.getByTestId("gh-user").textContent).toBe("tosca");
    expect(within(screen.getByTestId("gh-scopes")).getAllByText(/./).map((e) => e.textContent)).toEqual(["repo", "read:org"]);

    const rows = within(screen.getByTestId("rate-limits")).getAllByRole("row").slice(1);
    const cells = rows.map((r) => within(r).getAllByRole("cell").map((c) => c.textContent));
    expect(rows.map((r) => r.dataset.resource)).toEqual(["core", "graphql"]);
    expect(cells).toEqual([
      ["188", "5,000", "4,812", "14:52"],
      ["5,000", "5,000", "0", "15:05"],
    ]);
    expect(screen.getByRole("meter", { name: "graphql remaining" }).getAttribute("aria-valuenow")).toBe("0");
  });

  it.each([
    ["gh missing", { error: "GhMissing" }, "missing", "gh is not installed"],
    ["not authenticated", { ok: { ...GH_OK, authenticated: false } }, "unauthenticated", "gh is not signed in"],
    ["missing read:org", { ok: { ...GH_OK, scopes: ["repo"], has_read_org: false } }, "missing-scope", "Missing scope: read:org"],
    ["failed", { error: "Network" }, "failed", "Couldn't check gh"],
  ] as const)("%s has its own state", async (_n, gh, state, title) => {
    const api = mockApi(gh as never);
    await openStatus(api);
    await waitFor(() => expect(screen.getByTestId("gh-panel").dataset.state).toBe(state));
    expect(screen.getByTestId("gh-title").textContent).toBe(title);
  });

  it("missing read:org is flagged next to the scopes", async () => {
    await openStatus(mockApi({ ok: { ...GH_OK, scopes: ["repo"], has_read_org: false } }));
    await waitFor(() => expect(screen.getByTestId("gh-scopes").textContent).toContain("read:org missing"));
  });

  it("shows loading, then the result; Re-check asks gh again", async () => {
    const api = mockApi();
    const d = deferred<Awaited<ReturnType<MockApi["checkGh"]>>>();
    api.checkGh = () => {
      api.calls.checkGh++;
      return d.promise;
    };
    await openStatus(api);
    expect(screen.getByTestId("gh-panel").dataset.state).toBe("loading");
    expect(screen.getByRole("button", { name: "Re-check" }).hasAttribute("disabled")).toBe(true);
    d.resolve({ ok: GH_OK });
    await waitFor(() => expect(screen.getByTestId("gh-panel").dataset.state).toBe("ok"));
    api.checkGh = async () => {
      api.calls.checkGh++;
      return { error: "NotAuthenticated" };
    };
    await fireEvent.click(screen.getByRole("button", { name: "Re-check" }));
    await waitFor(() => expect(screen.getByTestId("gh-panel").dataset.state).toBe("unauthenticated"));
    expect(api.calls.checkGh).toBe(2);
  });

  it("a thrown backend error shows only a typed code", async () => {
    const api = mockApi();
    api.checkGh = async () => {
      api.calls.checkGh++;
      throw new Error("gh: token ghp_LEAK expired at /home/tom/.config/gh");
    };
    await openStatus(api);
    await waitFor(() => expect(screen.getByTestId("gh-failure").textContent).toBe("code: Unknown"));
    expect(document.body.textContent).not.toContain("ghp_LEAK");
  });
});

// --- U17 clause 2 (#41): Refresh calls refresh; refusals are messages ---
describe("U17 clause 2 (#41): Refresh button", () => {
  it.each([
    ["Started", "Sync started."],
    ["AlreadyRunning", "A sync is already running; it will finish on its own."],
    ["Paused", "Sync is paused: the rate limit is nearly used up. It resumes after the reset."],
    ["NotDue", "Not due yet: the last sync was moments ago."],
    ["Unavailable", "Sync is unavailable: the local database could not be opened."],
  ] as const)("%s shows as a status message, not an alert", async (outcome, text) => {
    const api = mockApi();
    api.refreshImpl = async () => ({ ok: outcome });
    await openStatus(api);
    await fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    const msg = await screen.findByTestId("refresh-msg");
    expect(api.calls.refresh).toBe(1);
    expect(msg.textContent).toBe(text);
    expect(msg.getAttribute("role")).toBe("status");
    expect(msg.dataset.outcome).toBe(outcome);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("a failed call is the only alert, with no backend text", async () => {
    const api = mockApi();
    api.refreshImpl = async () => {
      throw new Error("IPC panic: secret");
    };
    await openStatus(api);
    await fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Refresh failed (Unknown).");
    expect(document.body.textContent).not.toContain("secret");
  });

  it("is disabled while the call is in flight and double-click safe", async () => {
    const api = mockApi();
    const d = deferred<{ ok: "Started" }>();
    api.refreshImpl = () => d.promise;
    await openStatus(api);
    const btn = screen.getByRole("button", { name: "Refresh" });
    await fireEvent.click(btn);
    await fireEvent.click(btn);
    await fireEvent.dblClick(btn);
    btn.click(); // a native click that ignores the disabled check in tests
    expect(api.calls.refresh).toBe(1);
    expect(btn.hasAttribute("disabled")).toBe(true);
    expect(btn.textContent).toBe("Refreshing…");
    d.resolve({ ok: "Started" });
    await waitFor(() => expect(btn.hasAttribute("disabled")).toBe(false));
    expect(screen.getByTestId("refresh-msg").textContent).toBe("Sync started.");
    await fireEvent.click(btn);
    expect(api.calls.refresh).toBe(2);
  });
});

// --- U17 clause 3 (#41): live progress and per-org results ---
describe("U17 clause 3 (#41): live progress on screen", () => {
  it("progress drives Syncing n/N and done lists each org with its code only", async () => {
    const api = mockApi();
    await openStatus(api);
    const run = () => screen.getByTestId("sync-run").textContent;
    expect(run()).toBe("No sync this session yet.");
    api.emitProgress({ org: "acme", done: 1, total: 3, prs: 4, failed: 0, error: null });
    await waitFor(() => expect(run()).toBe("Syncing 1/3"));
    api.emitProgress({ org: "lumen-labs", done: 2, total: 3, prs: 0, failed: 1, error: "Forbidden" });
    await waitFor(() => expect(run()).toBe("Syncing 2/3"));
    api.emitDone({
      ok: false,
      started_at: "2026-11-18T14:00:00Z",
      finished_at: "2026-11-18T14:01:00Z",
      error: null,
      orgs: [
        { org: "acme", ok: true, prs: 4, error: null },
        { org: "lumen-labs", ok: false, prs: 0, error: "Forbidden" },
        { org: "beta", ok: false, prs: 0, error: "SamlRequired: visit https://x" as never },
      ],
    });
    await waitFor(() => expect(run()).toBe("Synced at 14:01: 2 of 3 orgs failed"));
    const items = within(screen.getByTestId("org-results")).getAllByRole("listitem");
    const text = items.map((li) => li.textContent?.replace(/\s+/g, " ").trim());
    expect(text).toEqual(["acme 4 PRs", "lumen-labs Forbidden", "beta Unknown"]);
    expect(document.body.textContent).not.toContain("SamlRequired");
  });

  it("a new run right after a done shows Syncing 1/N at its first progress", async () => {
    const api = mockApi();
    let now = Date.UTC(2026, 10, 18, 10, 0);
    await openStatus(api, { clock: () => now });
    const run = () => screen.getByTestId("sync-run").textContent;
    api.emitProgress({ org: "a", done: 1, total: 2, prs: 1, failed: 0, error: null });
    api.emitProgress({ org: "b", done: 2, total: 2, prs: 1, failed: 0, error: null });
    api.emitDone({
      ok: true,
      started_at: "2026-11-18T10:00:00Z",
      finished_at: "2026-11-18T10:01:00Z",
      error: null,
      orgs: [
        { org: "a", ok: true, prs: 1, error: null },
        { org: "b", ok: true, prs: 1, error: null },
      ],
    });
    await waitFor(() => expect(run()).toBe("Synced at 10:01"));
    now += 3_000;
    api.emitProgress({ org: "a", done: 1, total: 2, prs: 1, failed: 0, error: null });
    await waitFor(() => expect(run()).toBe("Syncing 1/2"));
    expect(screen.queryByTestId("org-results")).toBeNull();
  });

  it("a missed done event stalls via the injected clock instead of sticking", async () => {
    const api = mockApi();
    let now = Date.UTC(2026, 10, 18, 14, 0);
    await openStatus(api, { clock: () => now, staleMs: 60_000, tickMs: 10 });
    api.emitProgress({ org: "acme", done: 1, total: 3, prs: 4, failed: 0, error: null });
    await waitFor(() => expect(screen.getByTestId("sync-run").textContent).toBe("Syncing 1/3"));
    now += 59_000;
    await new Promise((r) => setTimeout(r, 40));
    expect(screen.getByTestId("sync-run").textContent).toBe("Syncing 1/3");
    now += 1_000;
    await waitFor(() =>
      expect(screen.getByTestId("sync-run").textContent).toBe("No sync update since 14:00; the run may have stopped."),
    );
  });
});

// --- U7 clause 2 (#56): status screen with Detail-phase events ---
describe("U7 clause 2 (#56): status screen keeps per-org text through the detail phase", () => {
  const done = (over: Record<string, unknown> = {}) => ({
    ok: true,
    started_at: "2026-11-18T14:00:00Z",
    finished_at: "2026-11-18T14:01:00Z",
    error: null,
    orgs: [
      { org: "acme", ok: true, prs: 4, error: null },
      { org: "beta", ok: true, prs: 2, error: null },
    ],
    ...over,
  });

  it("clause 2: Detail events show a separate detail line; the per-org headline and org list never gain an unnamed org", async () => {
    const api = mockApi();
    await openStatus(api);
    const run = () => screen.getByTestId("sync-run").textContent;
    api.emitProgress({ phase: "Discovery", org: "acme", done: 1, total: 2, prs: 4, failed: 0, error: null });
    api.emitProgress({ phase: "Discovery", org: "beta", done: 2, total: 2, prs: 2, failed: 0, error: null });
    await waitFor(() => expect(run()).toBe("Syncing 2/2"));
    expect(screen.queryByTestId("sync-detail")).toBeNull();
    api.emitProgress({ phase: "Detail", org: "", done: 1, total: 3, prs: 10, failed: 0, error: null });
    await waitFor(() => expect(screen.getByTestId("sync-detail").textContent).toBe("PR details: batch 1/3"));
    expect(run()).toBe("Syncing 2/2");
    api.emitDone(done({ detail_prs: 25, detail_error: null }));
    await waitFor(() => expect(run()).toBe("Synced at 14:01"));
    expect(screen.getByTestId("sync-detail").textContent).toBe("PR details: 25 PRs updated");
    const items = within(screen.getByTestId("org-results")).getAllByRole("listitem");
    expect(items.map((li) => li.textContent?.replace(/\s+/g, " ").trim())).toEqual(["acme 4 PRs", "beta 2 PRs"]);
    expect(document.body.textContent).not.toContain("unnamed org");
  });

  it("clause 2: an old payload run (no phase, no detail fields) renders exactly as before, with no detail line", async () => {
    const api = mockApi();
    await openStatus(api);
    const run = () => screen.getByTestId("sync-run").textContent;
    api.emitProgress({ org: "acme", done: 1, total: 2, prs: 4, failed: 0, error: null });
    await waitFor(() => expect(run()).toBe("Syncing 1/2"));
    api.emitDone({ ok: true, started_at: "2026-11-18T14:00:00Z", finished_at: "2026-11-18T14:01:00Z", error: null, orgs: done().orgs });
    await waitFor(() => expect(run()).toBe("Synced at 14:01"));
    expect(screen.queryByTestId("sync-detail")).toBeNull();
  });

  it("clause 2: a detail failure is named in the headline; discovery's org rows stay", async () => {
    const api = mockApi();
    await openStatus(api);
    api.emitDone(done({ ok: false, detail_prs: 0, detail_error: "RateLimited" }));
    await waitFor(() => expect(screen.getByTestId("sync-run").textContent).toBe("Synced at 14:01; PR details failed (RateLimited)"));
    expect(within(screen.getByTestId("org-results")).getAllByRole("listitem")).toHaveLength(2);
  });
});

// --- U19 clause 2 (#57): the screen names org and detail failures together; sweep line is additive ---
describe("U19 clause 2 (#57): status screen names both failures; hostile detail_error stays a code", () => {
  const orgs = [
    { org: "acme", ok: true, prs: 4, error: null },
    { org: "beta", ok: false, prs: 0, error: "Forbidden" as const },
  ];
  const base = { ok: false, started_at: "2026-11-18T14:00:00Z", finished_at: "2026-11-18T14:01:00Z", error: null, orgs };

  it("clause 2: an org failure and a detail failure are both named in the headline", async () => {
    const api = mockApi();
    await openStatus(api);
    api.emitDone({ ...base, detail_prs: 0, detail_error: "RateLimited" });
    await waitFor(() =>
      expect(screen.getByTestId("sync-run").textContent).toBe("Synced at 14:01: 1 of 2 orgs failed; PR details failed (RateLimited)"),
    );
    expect(screen.queryByTestId("sync-sweep")).toBeNull();
  });

  it("clause 3: a hostile detail_error renders as Unknown on screen", async () => {
    const api = mockApi();
    await openStatus(api);
    // Deliberately outside the generated type: the payload is hostile.
    api.emitDone({ ...base, detail_error: { message: "<b>ghp_secret</b>" } } as unknown as Parameters<MockApi["emitDone"]>[0]);
    await waitFor(() => expect(screen.getByTestId("sync-run").textContent).toBe("Synced at 14:01: 1 of 2 orgs failed; PR details failed (Unknown)"));
    expect(document.body.textContent).not.toContain("ghp_");
  });

  it("clause 2: a sweep that ran shows its own line; the headline is unchanged", async () => {
    const api = mockApi();
    await openStatus(api);
    api.emitDone({ ...base, ok: true, orgs: [orgs[0]], detail_prs: 2, detail_error: null, sweep_ran: true, sweep_closed: 2, sweep_unverifiable: 0, sweep_error: null });
    await waitFor(() => expect(screen.getByTestId("sync-run").textContent).toBe("Synced at 14:01"));
    expect(screen.getByTestId("sync-sweep").textContent).toBe("Closed-PR sweep: 2 PRs closed, 0 unverifiable");
  });
});

// --- U19 clause 1 (#53): the title-bar pill leaves Syncing after a missed done ---
// --- U19 clause 2 (#53): App takes the clock and staleness period as props ---
// --- U19 clause 3 (#53): a later event restores the title-bar pill ---
describe("U19 clauses 1-3 (#53): title-bar pill after a missed done event", () => {
  const pill = () => screen.getByTestId("sync-pill");

  it("clause 1, 2, 3: the pill stalls by the injected clock and a later event restores it", async () => {
    const api = mockApi();
    let now = Date.UTC(2026, 10, 18, 14, 0);
    await openStatus(api, { clock: () => now, staleMs: 60_000, tickMs: 10 });
    api.emitProgress({ org: "acme", done: 1, total: 3, prs: 4, failed: 0, error: null });
    await waitFor(() => expect(pill().textContent).toBe("Syncing 1/3"));
    now += 59_000;
    await new Promise((r) => setTimeout(r, 40));
    expect(pill().textContent).toBe("Syncing 1/3");
    now += 1_000;
    await waitFor(() => expect(pill().textContent).toBe("Sync stalled (last update 14:00)"));
    expect(pill().dataset.kind).toBe("stalled");
    api.emitProgress({ org: "beta", done: 2, total: 3, prs: 1, failed: 0, error: null });
    await waitFor(() => expect(pill().textContent).toBe("Syncing 2/3"));
    now += 60_000;
    await waitFor(() => expect(pill().textContent).toBe("Sync stalled (last update 14:01)"));
    api.emitDone({ ok: true, started_at: "2026-11-18T14:00:00Z", finished_at: "2026-11-18T14:02:00Z", error: null, orgs: [] });
    await waitFor(() => expect(pill().textContent).toBe("Synced"));
  });
});
