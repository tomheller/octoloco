import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import OrgFailures from "./OrgFailures.svelte";

const orgs = [
  { org: "acme", ok: true, prs: 4, error: null },
  { org: "lumen-labs", ok: false, prs: 0, error: "Forbidden" },
];

describe("partial sync failure", () => {
  it("shows a card for each failed org only, with a fixed-text reason and the last good time", () => {
    render(OrgFailures, { orgs, lastGood: "13:40" });
    const cards = screen.getAllByTestId("org-failure");
    expect(cards).toHaveLength(1);
    expect(cards[0].textContent).toContain("lumen-labs didn't sync");
    expect(cards[0].textContent).toContain("SAML");
    expect(cards[0].textContent).toContain("last good: 13:40");
  });

  it("unknown codes get a generic line, not backend text", () => {
    render(OrgFailures, { orgs: [{ org: "x", ok: false, prs: 0, error: "Unknown" }] });
    expect(screen.getByTestId("org-failure").textContent).toContain("GitHub returned an error");
  });

  it("nothing renders when every org synced; Retry calls back", async () => {
    const onretry = vi.fn();
    const { unmount } = render(OrgFailures, { orgs, onretry });
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(onretry).toHaveBeenCalledOnce();
    unmount();
    render(OrgFailures, { orgs: [orgs[0]] });
    expect(screen.queryByTestId("org-failure")).toBeNull();
  });
});
