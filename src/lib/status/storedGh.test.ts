// R4 (item 115): App renders the gh status from the stored check and starts
// the live check in the background; gh://status updates it, and a failed
// refresh leaves the last stored status showing.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import App from "../../App.svelte";
import type { StoredGhStatus_Serialize } from "../bindings";
import { CHECKED_AT, GH_OK, mockApi, storedFrom, type MockApi } from "../shell/mockApi";
import { storedGhResult } from "./storedGh";

const utc = (ms: number) => new Date(ms).toISOString().slice(11, 16);
const never = <T,>() => new Promise<T>(() => {});

function stored(over: Partial<StoredGhStatus_Serialize> = {}): StoredGhStatus_Serialize {
  return { ...GH_OK, checked_at: CHECKED_AT, error: null, ...over };
}

async function openStatus(api: MockApi) {
  render(App, { api, formatTime: utc });
  await fireEvent.click(screen.getByRole("button", { name: "Open sync and gh status" }));
  await screen.findByRole("heading", { level: 1, name: "Sync & gh status" });
}

const panel = () => screen.getByTestId("gh-panel");
const sidebarGh = () => screen.getByTestId("gh-status").textContent;

// --- clause 1: render from get_gh_status, refresh in the background ---
describe("R4 clause 1 (item 115): the gh status renders from the stored check", () => {
  it("shows the stored status while refresh_gh_status never answers", async () => {
    const api = mockApi();
    api.getGhStatusImpl = async () => ({ ok: stored({ user: "stored-user" }) });
    api.refreshGhStatusImpl = never;
    await openStatus(api);
    await waitFor(() => expect(screen.getByTestId("gh-title").textContent).toBe("Authenticated as stored-user"));
    expect(panel().dataset.state).toBe("ok");
    expect(api.calls.getGhStatus).toBe(1);
    expect(api.calls.refreshGhStatus).toBe(1);
  });

  it("never calls the live check_gh to render", async () => {
    const api = mockApi();
    let live = 0;
    api.checkGh = async () => {
      live++;
      return { ok: GH_OK };
    };
    api.getGhStatusImpl = async () => ({ ok: stored() });
    render(App, { api, formatTime: utc });
    await waitFor(() => expect(api.calls.refreshGhStatus).toBe(1));
    await waitFor(() => expect(sidebarGh()).not.toBe(""));
    expect(live).toBe(0);
  });

  it("the stored read comes first; the refresh starts after it, not awaited", async () => {
    const api = mockApi();
    const order: string[] = [];
    api.getGhStatusImpl = async () => {
      order.push("read");
      return { ok: stored() };
    };
    api.refreshGhStatusImpl = () => {
      order.push("refresh");
      return never();
    };
    await openStatus(api);
    await waitFor(() => expect(panel().dataset.state).toBe("ok"));
    expect(order).toEqual(["read", "refresh"]);
  });

  it("nothing stored yet shows Checking until gh://status arrives", async () => {
    const api = mockApi();
    api.getGhStatusImpl = async () => ({ ok: null });
    api.refreshGhStatusImpl = never;
    await openStatus(api);
    await waitFor(() => expect(api.calls.refreshGhStatus).toBe(1));
    expect(panel().dataset.state).toBe("loading");
    api.emitGhStatus(stored({ user: "late" }));
    await waitFor(() => expect(screen.getByTestId("gh-title").textContent).toBe("Authenticated as late"));
  });

  it("a stored failed check shows its typed code; stored text that is not a code is Unknown", () => {
    expect(storedGhResult(storedFrom({ error: "GhMissing" }))).toEqual({ error: "GhMissing" });
    expect(storedGhResult(stored({ error: "Unknown" }))).toEqual({ error: "Unknown" });
    expect(storedGhResult(null)).toBeNull();
    expect(storedGhResult(stored())).toEqual({ ok: GH_OK });
  });

  it("Re-check reads the stored check again and starts another background refresh", async () => {
    const api = mockApi();
    api.refreshGhStatusImpl = never;
    await openStatus(api);
    await waitFor(() => expect(panel().dataset.state).toBe("ok"));
    api.getGhStatusImpl = async () => ({ ok: stored({ authenticated: false }) });
    await fireEvent.click(screen.getByRole("button", { name: "Re-check" }));
    await waitFor(() => expect(panel().dataset.state).toBe("unauthenticated"));
    expect(api.calls.getGhStatus).toBe(2);
    expect(api.calls.refreshGhStatus).toBe(2);
  });
});

// --- clause 2: gh://status updates; a failed refresh keeps the last status ---
describe("R4 clause 2 (item 115): gh://status updates the status; a failed refresh keeps it", () => {
  it("gh://status replaces the shown status without another read", async () => {
    const api = mockApi();
    await openStatus(api);
    await waitFor(() => expect(panel().dataset.state).toBe("ok"));
    const reads = api.calls.getGhStatus;
    api.emitGhStatus(stored({ scopes: ["repo"], has_read_org: false }));
    await waitFor(() => expect(panel().dataset.state).toBe("missing-scope"));
    api.emitGhStatus(storedFrom({ error: "NotAuthenticated" }));
    await waitFor(() => expect(panel().dataset.state).toBe("unauthenticated"));
    expect(api.calls.getGhStatus).toBe(reads);
  });

  it("a refresh that returns an error leaves the stored status showing", async () => {
    const api = mockApi();
    api.refreshGhStatusImpl = async () => ({ error: "Unknown" });
    await openStatus(api);
    await waitFor(() => expect(api.calls.refreshGhStatus).toBe(1));
    await waitFor(() => expect(panel().dataset.state).toBe("ok"));
    expect(screen.getByTestId("gh-title").textContent).toBe("Authenticated as tosca");
  });

  it("a refresh that throws leaves the stored status showing, and its text never shows", async () => {
    const api = mockApi();
    api.refreshGhStatusImpl = async () => {
      throw new Error("gh: token ghp_LEAK");
    };
    await openStatus(api);
    await waitFor(() => expect(api.calls.refreshGhStatus).toBe(1));
    await waitFor(() => expect(panel().dataset.state).toBe("ok"));
    expect(document.body.textContent).not.toContain("ghp_LEAK");
  });

  it("a failed re-read after a status was shown keeps that status", async () => {
    const api = mockApi();
    await openStatus(api);
    await waitFor(() => expect(panel().dataset.state).toBe("ok"));
    api.getGhStatusImpl = async () => ({ error: "Database" });
    await fireEvent.click(screen.getByRole("button", { name: "Re-check" }));
    await waitFor(() => expect(api.calls.getGhStatus).toBe(2));
    expect(panel().dataset.state).toBe("ok");
  });

  it("with nothing shown yet, a failed refresh shows a typed code instead of loading forever", async () => {
    const api = mockApi();
    api.getGhStatusImpl = async () => ({ ok: null });
    api.refreshGhStatusImpl = async () => {
      throw new Error("boom");
    };
    await openStatus(api);
    await waitFor(() => expect(panel().dataset.state).toBe("failed"));
    expect(screen.getByTestId("gh-failure").textContent).toBe("code: Unknown");
  });
});
