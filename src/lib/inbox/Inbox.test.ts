// U1 / U3 / U6 (#73): the Inbox screen in jsdom. The App is rendered with the
// mock Api (no Tauri, no network, no gh); the inbox store loads through the
// Api wrapper only, and the App's own central keymap is attached to window.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "../../App.svelte";
import type { Bucket, InboxError, InboxRow_Serialize, InboxTally } from "../bindings";
import { createKeymap } from "../keyboard/keymap";
import { GH_OK, mockApi, type MockApi } from "../shell/mockApi";
import { inboxRow } from "./fixtures";
import Inbox from "./Inbox.svelte";
import { createInboxScreen, type InboxScreenState } from "./screen";
import { rowKey } from "./virtual";

const NOW = Date.parse("2026-11-18T13:00:00Z"); // fixture rows were updated 3h earlier

const A = inboxRow({
  node_id: "PR_A",
  number: 11,
  title: "Fix login redirect",
  author_login: "mona",
  reason: "REVIEW_REQUESTED",
  ci_state: "FAILURE",
  review_decision: "CHANGES_REQUESTED",
  additions: 10,
  deletions: 2,
});
const P = inboxRow({
  node_id: "PR_P",
  number: 12,
  title: "Pinned rollout",
  reason: "MENTIONED",
  pinned: true,
  ci_state: null,
  review_decision: null,
  additions: null,
  deletions: null,
});
const W = inboxRow({ node_id: "PR_W", number: 13, title: "Waiting on reviewers", reason: "AWAITING_REVIEWERS", bucket: "WAITING" });
const D = inboxRow({ node_id: "PR_D", number: 14, title: "Merged last week", reason: "READY_TO_MERGE" });

const TALLY: InboxTally = { needs_me: 5, pinned: 1, waiting: 1, done: 1, snoozed: 0 };

function seeded(rows: Partial<Record<Bucket, InboxRow_Serialize[]>> = { NeedsMe: [A, P], Pinned: [P], Waiting: [W], Done: [D] }, tally: InboxTally = TALLY): MockApi {
  const api = mockApi();
  api.inbox = { rows, tally };
  return api;
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

const DONE = { ok: true, started_at: "2026-11-18T14:00:00Z", finished_at: "2026-11-18T14:01:00Z", error: null, orgs: [] };

const listbox = () => screen.getByRole("listbox", { name: "Inbox" });
const options = () => screen.queryAllByRole("option");
const optionKeys = () => options().map((o) => o.dataset.key);
const selectedKeys = () => options().filter((o) => o.getAttribute("aria-selected") === "true").map((o) => o.dataset.key);
const focusedKey = () => {
  const id = listbox().getAttribute("aria-activedescendant");
  return id ? document.getElementById(id)?.dataset.key ?? null : null;
};
const press = (key: string, target: Element | Document | Window = document.body) => {
  fireEvent.keyDown(target, { key });
  flushSync();
};

async function renderApp(api: MockApi) {
  render(App, { api });
  await waitFor(() => expect(screen.queryByTestId("inbox-loading")).toBeNull());
}

afterEach(() => vi.restoreAllMocks());

describe("U1 sidebar bucket views", () => {
  it.each([
    ["Pinned", "Pinned rollout"],
    ["Waiting", "Waiting on reviewers"],
    ["Done", "Merged last week"],
  ] as const)("shows only the %s API bucket", async (bucket, title) => {
    await renderApp(seeded());
    fireEvent.click(screen.getByRole("link", { name: bucket }));

    await waitFor(() => expect(screen.getByRole("heading", { name: bucket })).toBeTruthy());
    expect(screen.getByRole("listbox", { name: bucket })).toBeTruthy();
    expect(screen.getAllByTestId("section-header").map((h) => h.dataset.section)).toEqual([bucket]);
    expect(screen.getByText(title)).toBeTruthy();
    expect(screen.getAllByTestId("inbox-row").map((row) => row.dataset.bucket)).toEqual([bucket]);
    expect(screen.getByRole("link", { name: bucket }).getAttribute("aria-current")).toBe("page");
  });

  it("returns from a selected bucket to the full multi-section Inbox", async () => {
    await renderApp(seeded());
    fireEvent.click(screen.getByRole("link", { name: "Waiting" }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Waiting" })).toBeTruthy());

    fireEvent.click(screen.getByRole("link", { name: "Inbox" }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Inbox" })).toBeTruthy());
    expect(screen.getAllByTestId("section-header").map((h) => h.dataset.section)).toEqual([
      "NeedsMe",
      "Pinned",
      "Waiting",
      "Done",
    ]);
  });
});

// --- U1 clause 1 (#73): loads through the wrapper, renders sections, chips, headline ---
describe("U1 clause 1 (#73): Inbox loads each bucket and the tally through the Api wrapper", () => {
  it("clause 1: calls inbox_list for each of the four buckets and inbox_counts through the wrapper, nothing else", async () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    const api = seeded();
    await renderApp(api);
    expect([...api.calls.inboxList].sort()).toEqual(
      ([["Done", null], ["NeedsMe", null], ["Pinned", null], ["Snoozed", null], ["Waiting", null]] as const).map((x) => [...x]),
    );
    expect(api.calls.inboxCounts).toBe(1);
    expect(api.calls.refresh).toBe(0); // loading the inbox never starts a sync
    expect(fetchSpy).not.toHaveBeenCalled();
  });

  it("clause 1: the screen modules import only types from the bindings and never Tauri, so only the Api wrapper is called", () => {
    for (const f of ["./screen.ts", "./Inbox.svelte", "./InboxDetail.svelte", "./rowMeta.ts"]) {
      const src = readFileSync(fileURLToPath(new URL(f, import.meta.url)), "utf8");
      expect(src).not.toMatch(/@tauri-apps/);
      expect(src).not.toMatch(/\bcommands\b\s*[.,}]/);
      for (const m of src.matchAll(/import\s+(type\s+)?[^;]*from\s+"([^"]*bindings)"/g)) expect(m[1]).toBe("type ");
    }
  });

  it("clause 1: renders only what the wrapper returned: one option per returned row, ids from the lists", async () => {
    const api = seeded();
    await renderApp(api);
    // Waiting and Done start collapsed: their headers show, their rows do not.
    expect(optionKeys()).toEqual([rowKey("NeedsMe", "PR_A"), rowKey("NeedsMe", "PR_P"), rowKey("Pinned", "PR_P")]);
    // A sync-done refresh re-reads the wrapper and shows only the new lists.
    api.inbox = { rows: { NeedsMe: [A] }, tally: { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 } };
    api.emitDone(DONE);
    await waitFor(() => expect(optionKeys()).toEqual([rowKey("NeedsMe", "PR_A")]));
    expect(screen.queryByText("Pinned rollout")).toBeNull();
  });

  it("clause 1: sections in order with tally counts, reason chips with icon + label + tokens, N left from the tally", async () => {
    await renderApp(seeded());
    const headers = screen.getAllByTestId("section-header");
    expect(headers.map((h) => h.dataset.section)).toEqual(["NeedsMe", "Pinned", "Waiting", "Done"]);
    expect(headers.map((h) => within(h).getByTestId("section-count").textContent)).toEqual(["5", "1", "1", "1"]);
    expect(headers.map((h) => within(h).getByRole("button").getAttribute("aria-expanded"))).toEqual(["true", "true", "false", "false"]);

    const head = screen.getByTestId("inbox-headline");
    expect(head.dataset.kind).toBe("left");
    expect(head.textContent?.replace(/\s+/g, " ").trim()).toBe("5 left"); // tally, not the 2 listed rows
    expect(screen.queryByTestId("inbox-zero")).toBeNull();

    const a = options().find((o) => o.dataset.key === rowKey("NeedsMe", "PR_A"))!;
    const chip = within(a).getByTestId("reason-chip");
    expect(chip.textContent?.trim()).toBe("Review requested");
    expect(chip.dataset.icon).toBe("eye");
    expect(chip.querySelector("svg path")?.getAttribute("d")).toBeTruthy();
    expect(chip.getAttribute("style")).toContain("var(--needs-bg)");
    expect(chip.getAttribute("style")).toContain("var(--needs-fg)");
    expect(chip.getAttribute("style")).not.toMatch(/#[0-9a-f]{3,8}\b/i);
    expect(within(a).getByTestId("row-ref").textContent).toBe("acme/app#11");
    expect(within(a).getByTestId("row-title").textContent).toBe("Fix login redirect");
    expect(within(a).getByTestId("row-author").textContent).toBe("mona");
    const ci = within(a).getByTestId("row-ci");
    expect([ci.dataset.state, ci.textContent]).toEqual(["fail", "CI failing"]); // shape + text, not colour alone
    const rv = within(a).getByTestId("row-review");
    expect([rv.dataset.state, rv.textContent]).toEqual(["changes", "Changes requested"]);
    expect(within(a).getByTestId("row-add").textContent).toBe("+10");
    expect(within(a).getByTestId("row-del").textContent).toBe("−2");

    // A row without stored CI / review / diff shows the no-CI dash and nothing else.
    const p = options().find((o) => o.dataset.key === rowKey("NeedsMe", "PR_P"))!;
    expect(within(p).getByTestId("row-ci").dataset.state).toBe("none");
    expect(within(p).queryByTestId("row-review")).toBeNull();
    expect(within(p).queryByTestId("row-add")).toBeNull();
    expect(within(p).getByTestId("reason-chip").textContent?.trim()).toBe("Mentioned");
  });

  it("clause 1: a pinned PR appears in Pinned and in Needs me, as two rows with one selection", async () => {
    await renderApp(seeded());
    const copies = options().filter((o) => o.dataset.id === "PR_P");
    expect(copies.map((o) => o.dataset.key)).toEqual([rowKey("NeedsMe", "PR_P"), rowKey("Pinned", "PR_P")]);
    await fireEvent.click(within(copies[1]).getByTestId("row-title"));
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "PR_P"), rowKey("Pinned", "PR_P")]);
  });

  it("clause 1: collapsed Waiting and Done expand from their header and show their rows", async () => {
    await renderApp(seeded());
    const waiting = screen.getAllByTestId("section-header").find((h) => h.dataset.section === "Waiting")!;
    await fireEvent.click(within(waiting).getByRole("button"));
    expect(optionKeys()).toContain(rowKey("Waiting", "PR_W"));
    expect(within(options().find((o) => o.dataset.id === "PR_W")!).getByTestId("reason-chip").textContent?.trim()).toBe("Awaiting reviewers");
  });

  it("clause 1 (U6): at inbox zero the headline says Inbox zero and the Needs me section shows the empty state", async () => {
    await renderApp(seeded({ Pinned: [P] }, { needs_me: 0, pinned: 1, waiting: 0, done: 0, snoozed: 0 }));
    expect(screen.getByTestId("inbox-headline").dataset.kind).toBe("inbox-zero");
    expect(screen.getByTestId("inbox-headline").textContent).toBe("Inbox zero");
    const zero = screen.getByTestId("inbox-zero");
    expect(zero.textContent).toMatch(/Nothing needs you right now/);
    // The empty state sits right under the Needs me header, before Pinned.
    const order = [...listbox().querySelectorAll("[data-key]")].map((e) => (e as HTMLElement).dataset.key);
    expect(order.slice(0, 3)).toEqual(["section:NeedsMe", "empty:NeedsMe", "section:Pinned"]);
    expect(optionKeys()).toEqual([rowKey("Pinned", "PR_P")]);
  });
});

describe("U8 (#150): resurfaced activity marker", () => {
  it("shows the back marker when the current head differs from the last viewed head", async () => {
    const resurfaced = inboxRow({ node_id: "PR_BACK", head_sha: "new-head", last_viewed_sha: "old-head" });
    const api = seeded({ NeedsMe: [resurfaced] }, { needs_me: 1, pinned: 0, waiting: 0, done: 0, snoozed: 0 });
    await renderApp(api);
    expect(screen.getByTestId("new-activity-marker").textContent).toBe("back · new activity");
  });

  it("does not show the marker when the head has not changed or was never viewed", async () => {
    const unchanged = inboxRow({ node_id: "PR_SAME", head_sha: "same", last_viewed_sha: "same" });
    const neverViewed = inboxRow({ node_id: "PR_NEW", head_sha: "new", last_viewed_sha: null });
    const api = seeded({ NeedsMe: [unchanged, neverViewed] }, { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 });
    await renderApp(api);
    expect(screen.queryByTestId("new-activity-marker")).toBeNull();
  });
});

// --- U1 clause 2 (#73): j/k across sections, Enter opens once, selection survives refresh ---
describe("U1 clause 2 (#73): keyboard selection with the central keymap on window", () => {
  it("clause 2: j and k move the selection across sections, skipping headers", async () => {
    await renderApp(seeded());
    press("j");
    expect(focusedKey()).toBe(rowKey("NeedsMe", "PR_A"));
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "PR_A")]);
    press("j");
    expect(focusedKey()).toBe(rowKey("NeedsMe", "PR_P"));
    press("j"); // over the Pinned header into the next section
    expect(focusedKey()).toBe(rowKey("Pinned", "PR_P"));
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "PR_P"), rowKey("Pinned", "PR_P")]);
    press("j"); // clamped at the end (Waiting and Done are collapsed)
    expect(focusedKey()).toBe(rowKey("Pinned", "PR_P"));
    press("k");
    press("k");
    expect(focusedKey()).toBe(rowKey("NeedsMe", "PR_A"));
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "PR_A")]);
  });

  it("clause 2: Enter opens the detail slot for the selected PR, title and url as text (App keymap)", async () => {
    await renderApp(seeded());
    expect(screen.queryByTestId("detail-title")).toBeNull();
    press("j");
    press("Enter", listbox());
    const slot = screen.getByTestId("detail-slot");
    expect(slot.dataset.id).toBe("PR_A");
    expect(within(slot).getByTestId("detail-title").textContent).toBe("Fix login redirect");
    expect(within(slot).getByTestId("detail-url").textContent).toBe(A.url);
    // The URL is a link that opens in the browser (never navigates the app window).
    expect(within(slot).getByTestId("detail-url").querySelector("a")?.getAttribute("href")).toBe(A.url);
  });

  it("clause 2: Enter opens exactly once per press with the real keymap attached to window", async () => {
    const km = createKeymap({ platform: "other" });
    const detach = km.attach(window);
    const opened: string[] = [];
    const store = createInboxScreen(seeded());
    await store.refresh();
    render(Inbox, { inbox: store.state, keymap: km, now: NOW, viewportHeight: 600, onopen: (id: string) => opened.push(id) });
    press("j");
    press("Enter", listbox());
    expect(opened).toEqual(["PR_A"]);
    press("Enter", listbox());
    expect(opened).toEqual(["PR_A", "PR_A"]);
    press("j");
    press("Enter", document.body);
    expect(opened).toEqual(["PR_A", "PR_A", "PR_P"]);
    detach();
    km.dispose();
  });

  it("clause 2: the selection survives a refresh of the same data (same PR ids)", async () => {
    const api = seeded();
    await renderApp(api);
    press("j");
    press("j");
    press("j");
    expect(focusedKey()).toBe(rowKey("Pinned", "PR_P"));
    api.emitDone(DONE);
    await waitFor(() => expect(api.calls.inboxCounts).toBe(2));
    await waitFor(() => expect(optionKeys().length).toBe(3));
    expect(focusedKey()).toBe(rowKey("Pinned", "PR_P"));
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "PR_P"), rowKey("Pinned", "PR_P")]);
  });

  it("clause 2: the selection follows the PR, not the index, when the same PRs come back reordered", async () => {
    const api = seeded();
    await renderApp(api);
    press("j");
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "PR_A")]);
    api.inbox = { ...api.inbox, rows: { ...api.inbox.rows, NeedsMe: [P, A] } };
    api.emitDone(DONE);
    await waitFor(() => expect(optionKeys()[0]).toBe(rowKey("NeedsMe", "PR_P")));
    expect(selectedKeys()).toEqual([rowKey("NeedsMe", "PR_A")]);
    expect(focusedKey()).toBe(rowKey("NeedsMe", "PR_A"));
    press("Enter", listbox());
    expect(screen.getByTestId("detail-slot").dataset.id).toBe("PR_A");
  });
});

// --- U1 clause 3 (#73): error codes over last good data; loading vs empty ---
describe("U1 clause 3 (#73): InboxError codes as code-based messages; loading and empty are distinct", () => {
  const HOSTILE = "SQLITE_ERROR near users: token ghp_SECRET <img src=x onerror=alert(1)>";

  it("clause 3: a failed refresh shows the code's message over the last good data", async () => {
    const api = seeded();
    await renderApp(api);
    expect(optionKeys().length).toBe(3);
    api.inboxListImpl = async () => ({ error: "Database" as InboxError });
    api.emitDone(DONE);
    const banner = await screen.findByTestId("inbox-error");
    expect(banner.dataset.code).toBe("Database");
    expect(banner.textContent).toMatch(/Couldn't read the local database/);
    expect(banner.textContent).not.toMatch(/Code:/);
    // Last good data still on screen.
    expect(optionKeys()).toEqual([rowKey("NeedsMe", "PR_A"), rowKey("NeedsMe", "PR_P"), rowKey("Pinned", "PR_P")]);
    expect(screen.getByTestId("inbox-headline").textContent?.replace(/\s+/g, " ").trim()).toBe("5 left");
    // The next good refresh clears the error.
    api.inboxListImpl = async (b) => ({ ok: api.inbox.rows[b] ?? [] });
    api.emitDone(DONE);
    await waitFor(() => expect(screen.queryByTestId("inbox-error")).toBeNull());
  });

  it("clause 3: MissingMe on first load shows its message and no inbox-zero, not an empty inbox", async () => {
    const api = seeded();
    api.inboxCountsImpl = async () => ({ error: "MissingMe" as InboxError });
    await renderApp(api);
    const banner = await screen.findByTestId("inbox-error");
    expect(banner.dataset.code).toBe("MissingMe");
    expect(banner.textContent).toMatch(/No GitHub account yet/);
    expect(screen.queryByTestId("inbox-zero")).toBeNull();
    expect(screen.queryByTestId("inbox-headline")).toBeNull();
    expect(screen.queryByTestId("inbox-loading")).toBeNull();
  });

  it("clause 3: hostile error text (returned or thrown) never reaches the DOM; it shows as Unknown", async () => {
    const api = seeded();
    await renderApp(api);
    api.inboxListImpl = async () => ({ error: HOSTILE as unknown as InboxError });
    api.emitDone(DONE);
    await waitFor(() => expect(screen.getByTestId("inbox-error").dataset.code).toBe("Unknown"));
    expect(document.body.innerHTML).not.toContain("ghp_SECRET");
    expect(document.body.textContent).not.toContain("SQLITE_ERROR");

    api.inboxListImpl = async (b) => ({ ok: api.inbox.rows[b] ?? [] });
    api.inboxCountsImpl = async () => {
      throw new Error(HOSTILE);
    };
    api.emitDone(DONE);
    await waitFor(() => expect(api.calls.inboxCounts).toBe(3));
    await waitFor(() => expect(screen.getByTestId("inbox-error").dataset.code).toBe("Unknown"));
    expect(document.body.innerHTML).not.toContain("ghp_SECRET");
    expect(document.body.innerHTML).not.toContain("onerror");
    expect(optionKeys().length).toBe(3); // still the last good data
  });

  it("clause 3: loading shows a loading state, never the empty inbox; an empty load then shows inbox zero", async () => {
    const api = seeded({}, { needs_me: 0, pinned: 0, waiting: 0, done: 0, snoozed: 0 });
    const gate = deferred<void>();
    api.status = { ok: [{ scope: "discovery:acme", last_started: "2026-12-01T00:00:00Z", last_success: "2026-12-01T00:00:01Z", last_error: null }] };
    const counts = api.inboxCountsImpl;
    api.inboxCountsImpl = async () => {
      await gate.promise;
      return counts();
    };
    render(App, { api });
    const loading = await screen.findByTestId("inbox-loading");
    expect(loading.getAttribute("role")).toBe("status");
    expect(screen.queryByTestId("inbox-zero")).toBeNull();
    expect(screen.queryByTestId("inbox-headline")).toBeNull();
    expect(screen.queryByRole("listbox")).toBeNull();
    gate.resolve();
    await screen.findByTestId("inbox-zero");
    expect(screen.queryByTestId("inbox-loading")).toBeNull();
    expect(screen.getByTestId("inbox-headline").dataset.kind).toBe("inbox-zero");
  });

  it("clause 3: a component given an error state with no data renders the message only", () => {
    const st: InboxScreenState = { status: "error", data: null, error: "Database" };
    render(Inbox, { inbox: st, now: NOW, viewportHeight: 600 });
    expect(screen.getByRole("alert").dataset.code).toBe("Database");
    expect(screen.queryByTestId("inbox-loading")).toBeNull();
    expect(screen.queryByTestId("inbox-zero")).toBeNull();
  });
});

// --- U3 (#73): the inbox fills the shell's main slot with list + detail slot ---
describe("U3 (#73): inbox mounted in the shell", () => {
  it("U3: the default view after onboarding is the inbox, with list and detail slot in the main slot", async () => {
    await renderApp(seeded());
    const main = screen.getByRole("main");
    expect(within(main).getByRole("heading", { name: "Inbox" })).toBeTruthy();
    expect(within(main).getByRole("listbox", { name: "Inbox" })).toBeTruthy();
    expect(within(main).getByRole("complementary", { name: "Pull request detail" })).toBeTruthy();
  });

  it("U3: row ages come from remote_updated_at through the pure formatter", async () => {
    const store = createInboxScreen(seeded());
    await store.refresh();
    render(Inbox, { inbox: store.state, now: NOW, viewportHeight: 600 });
    const a = options().find((o) => o.dataset.key === rowKey("NeedsMe", "PR_A"))!;
    expect(within(a).getByTestId("row-age").textContent).toBe("3h");
  });
});

describe("U42: muting lives in the Workspaces view", () => {
  it("clause 1: the inbox renders no mute panel on load", async () => {
    const api = seeded();
    api.workspaceRepos = [{ repo_id: 1, full_name: "acme/app", muted: false }];
    await renderApp(api);
    expect(screen.queryByLabelText("Mute acme/app")).toBeNull();
    expect(document.querySelector(".workspace-mute")).toBeNull();
    expect(screen.queryByRole("heading", { name: "Repos and orgs" })).toBeNull();
    // the panel is one click away in the Workspaces view
    await fireEvent.click(screen.getByRole("button", { name: /Workspaces/ }));
    expect(await screen.findByLabelText("Mute acme/app")).toBeTruthy();
  });

  it("clause 2: the inbox shows no mute error on load, even when reading mutes fails", async () => {
    const api = seeded();
    api.listWorkspaceRepos = async () => ({ error: "Database" });
    await renderApp(api);
    expect(screen.queryByText(/Couldn't save the repo mute/)).toBeNull();
    expect(document.querySelector('[role="alert"].workspace-mute, .workspace-mute [role="alert"]')).toBeNull();
  });
});

// --- U41, U19: plain-language load errors ---
describe("U41: plain error sentences", () => {
  const errState = (error: "Unknown" | "Database" | "MissingMe"): InboxScreenState => ({ status: "error", data: null, error });
  const shown = () => screen.getByTestId("inbox-error");

  it("plain error: offline shows an offline sentence with no code", () => {
    render(Inbox, { inbox: errState("Unknown"), now: Date.now(), online: false });
    expect(shown().textContent).toMatch(/offline/i);
    expect(shown().textContent).not.toMatch(/Code:|Unknown/);
  });

  it("plain error: rate limited shows a rate-limit sentence with no code", () => {
    render(Inbox, { inbox: errState("Unknown"), now: Date.now(), online: true, rateLimited: true });
    expect(shown().textContent).toMatch(/rate limit/i);
    expect(shown().textContent).not.toMatch(/Code:|Unknown/);
  });

  it("plain error: unknown shows a generic sentence with no 'Code:' text", () => {
    render(Inbox, { inbox: errState("Unknown"), now: Date.now(), online: true });
    expect(shown().textContent).toMatch(/Something went wrong/);
    expect(shown().textContent).not.toMatch(/Code:/);
  });

  async function appWithLoadError(api: MockApi) {
    api.inboxListImpl = async () => ({ error: "Unknown" as InboxError });
    render(App, { api });
    return await screen.findByTestId("inbox-error");
  }

  it("plain error: in the app, remaining 0 in the gh status shows the rate-limit sentence", async () => {
    const api = seeded();
    const ok = { ...GH_OK, rate_limits: [{ resource: "graphql", remaining: 0, limit: 5000, reset: 4_102_444_800 }] };
    api.gh = { ok };
    const banner = await appWithLoadError(api);
    await waitFor(() => expect(banner.textContent).toMatch(/rate limit/i));
    expect(banner.textContent).not.toMatch(/Code:/);
  });

  it("plain error: in the app, offline shows the offline sentence", async () => {
    const spy = vi.spyOn(window.navigator, "onLine", "get").mockReturnValue(false);
    const banner = await appWithLoadError(seeded());
    expect(banner.textContent).toMatch(/offline/i);
    spy.mockRestore();
  });
});

describe("search suggestions in the inbox", () => {
  it("typing author: offers logins from the cached rows; Enter completes the word", async () => {
    const api = mockApi();
    api.inbox = {
      rows: { NeedsMe: [inboxRow({ node_id: "A", author_login: "priyar" }), inboxRow({ node_id: "B", author_login: "carol" })], Pinned: [], Waiting: [], Done: [] },
      tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 },
    };
    render(App, { api });
    await waitFor(() => expect(screen.getAllByRole("option").length).toBeGreaterThan(0));
    await fireEvent.keyDown(window, { key: "/" });
    const input = (await screen.findByTestId("search-input")) as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "author:p" } });
    const opts = await screen.findAllByTestId("search-suggestion");
    expect(opts.map((o) => o.textContent)).toEqual([expect.stringContaining("priyar")]);
    await fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(screen.getByTestId("filter-pill").textContent).toContain("priyar"));
    // The filter now narrows the list: the count is of the rows that match.
    expect(screen.getByTestId("search-count").textContent).toMatch(/^\d+ results? · searched locally/);
  });
});

describe("multiple accounts in the inbox", () => {
  function twoAccounts() {
    const api = mockApi();
    api.accounts = [
      { login: "tom", active: true, enabled: false, signed_in: true, orgs: ["acme"] },
      { login: "tom-work", active: false, enabled: true, signed_in: true, orgs: ["corp"] },
    ];
    api.inbox = {
      rows: {
        NeedsMe: [inboxRow({ node_id: "A", repo_full_name: "acme/web", title: "Personal PR" }), inboxRow({ node_id: "B", repo_full_name: "corp/api", title: "Work PR" })],
        Pinned: [],
        Waiting: [],
        Done: [],
      },
      tally: { needs_me: 2, pinned: 0, waiting: 0, done: 0, snoozed: 0 },
    };
    return api;
  }

  it("marks each row with its account, and account: narrows the list", async () => {
    render(App, { api: twoAccounts() });
    await waitFor(() => expect(screen.getAllByTestId("row-account").map((e) => e.textContent).sort()).toEqual(["tom", "tom-work"]));
    await fireEvent.keyDown(window, { key: "/" });
    const input = (await screen.findByTestId("search-input")) as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "account:tom-work" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(screen.getAllByTestId("row-title").map((e) => e.textContent)).toEqual(["Work PR"]));
    expect(screen.getByTestId("search-count").textContent).toContain("1 result");
  });

  it("account: is suggested only with two accounts", async () => {
    render(App, { api: twoAccounts() });
    await waitFor(() => expect(screen.getAllByTestId("row-account").length).toBe(2));
    await fireEvent.keyDown(window, { key: "/" });
    const input = (await screen.findByTestId("search-input")) as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "acc" } });
    expect((await screen.findAllByTestId("search-suggestion")).map((o) => o.textContent)).toEqual([expect.stringContaining("account:")]);
  });

  it("with one account there is no marker", async () => {
    const api = twoAccounts();
    api.accounts = [api.accounts[0]];
    render(App, { api });
    await waitFor(() => expect(screen.getAllByTestId("row-title").length).toBe(2));
    expect(screen.queryByTestId("row-account")).toBeNull();
  });
});

describe("reason filter", () => {
  it("a switched-on reason whose last row left cannot keep hiding the list", async () => {
    const a = inboxRow({ node_id: "PR_A", reason: "REVIEW_REQUESTED", title: "Alpha" });
    const b = inboxRow({ node_id: "PR_B", reason: "CI_FAILING", title: "Beta" });
    const mk = (rows: typeof a[]) => ({ status: "ready" as const, error: null, data: { rows: { NeedsMe: rows, Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: rows.length, pinned: 0, waiting: 0, done: 0, snoozed: 0 } } });
    const view = render(Inbox, { inbox: mk([a, b]) as never, now: Date.UTC(2026, 10, 20), viewportHeight: 600 });
    const chip = within(screen.getByTestId("reason-filters")).getAllByRole("button").find((x) => x.textContent?.includes("Review requested"))!;
    await fireEvent.click(chip);
    expect(screen.queryByText("Beta")).toBeNull();
    await view.rerender({ inbox: mk([b]) as never, now: Date.UTC(2026, 10, 20), viewportHeight: 600 });
    expect(screen.getByText("Beta")).toBeTruthy();
  });
});

describe("quick filter pills", () => {
  const rows = [
    inboxRow({ node_id: "PR_A", reason: "REVIEW_REQUESTED", title: "Alpha" }),
    inboxRow({ node_id: "PR_B", reason: "CI_FAILING", title: "Beta" }),
    inboxRow({ node_id: "PR_C", reason: "READY_TO_MERGE", title: "Gamma" }),
  ];
  const mk = (r: typeof rows) => ({ status: "ready" as const, error: null, data: { rows: { NeedsMe: r, Pinned: [], Waiting: [], Done: [] }, tally: { needs_me: r.length, pinned: 0, waiting: 0, done: 0, snoozed: 0 } } });
  const pill = (name: string) => within(screen.getByTestId("quick-filters")).getByRole("button", { name }) as HTMLButtonElement;

  it("Reviews, My PRs and CI narrow the list by reason group; the lit one and All clear it", async () => {
    render(Inbox, { inbox: mk(rows) as never, now: Date.UTC(2026, 10, 20), viewportHeight: 600 });
    expect(pill("All").getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(pill("Reviews"));
    expect(screen.getByText("Alpha")).toBeTruthy();
    expect(screen.queryByText("Beta")).toBeNull();
    expect(pill("Reviews").getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(pill("My PRs"));
    expect(screen.queryByText("Alpha")).toBeNull();
    expect(screen.getByText("Beta")).toBeTruthy();
    expect(screen.getByText("Gamma")).toBeTruthy();
    await fireEvent.click(pill("My PRs"));
    expect(screen.getByText("Alpha")).toBeTruthy();
    await fireEvent.click(pill("CI"));
    expect(screen.queryByText("Gamma")).toBeNull();
    await fireEvent.click(pill("All"));
    expect(screen.getByText("Gamma")).toBeTruthy();
  });

  it("a pill with no matching rows is disabled", () => {
    render(Inbox, { inbox: mk([rows[0]]) as never, now: Date.UTC(2026, 10, 20), viewportHeight: 600 });
    expect(pill("CI").disabled).toBe(true);
    expect(pill("Reviews").disabled).toBe(false);
  });
});
