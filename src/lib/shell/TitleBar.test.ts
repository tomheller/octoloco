// U33: the title bar shows the sync state; a banner appears only when sync is
// blocked; a SAML 403 for an org links to its browser SSO authorization.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import type { Pill } from "../status/pill";
import TitleBar, { ssoUrl } from "./TitleBar.svelte";

const synced: Pill = { kind: "synced", label: "Synced", tone: "neutral", icon: "sync" };
const unauthenticated: Pill = { kind: "unauthenticated", label: "Sign in to GitHub", tone: "fail", icon: "key" };

function base(pill: Pill, extra: Record<string, unknown> = {}) {
  return { pill, theme: "system" as const, onTheme: () => {}, ...extra };
}

describe("U33: title bar sync state and banners", () => {
  it("shows the sync state in the title bar", () => {
    render(TitleBar, base(synced));
    expect(screen.getByTestId("sync-pill").textContent).toContain("Synced");
    expect(screen.getByTestId("sync-pill").getAttribute("data-kind")).toBe("synced");
  });

  it("shows no banner while sync is not blocked", () => {
    render(TitleBar, base(synced));
    expect(screen.queryByTestId("blocked-banner")).toBeNull();
  });

  it("shows a banner when gh is not signed in", () => {
    render(TitleBar, base(unauthenticated));
    expect(screen.getByTestId("blocked-banner").textContent).toContain("Sign in to GitHub");
    expect(screen.queryByTestId("saml-link")).toBeNull();
  });

  it("a SAML 403 names its org and links to browser SSO authorization", async () => {
    const opened: string[] = [];
    render(TitleBar, base(synced, { samlOrgs: ["acme"], openUrl: async (u: string) => (opened.push(u), true) }));
    expect(screen.getByTestId("blocked-banner").textContent).toContain("SAML SSO blocks acme");
    await fireEvent.click(screen.getByTestId("saml-link"));
    expect(opened).toEqual(["https://github.com/orgs/acme/sso"]);
  });

  it("gives no SSO link for a name that is not an org", () => {
    render(TitleBar, base(synced, { samlOrgs: ["../evil"] }));
    expect(screen.getByTestId("blocked-banner")).toBeTruthy();
    expect(screen.queryByTestId("saml-link")).toBeNull();
    expect(ssoUrl("../evil")).toBeNull();
    expect(ssoUrl("acme")).toBe("https://github.com/orgs/acme/sso");
  });
});
