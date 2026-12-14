// Multi-account opt-in: off until enabled; one owner per org.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { mockApi } from "./mockApi";
import Accounts from "./Accounts.svelte";

function setup() {
  const api = mockApi();
  api.accounts = [
    { login: "tom", active: true, enabled: false, signed_in: true, orgs: ["acme"] },
    { login: "tom-work", active: false, enabled: false, signed_in: true, orgs: ["corp"] },
  ];
  let changed = 0;
  render(Accounts, { api, onchange: () => changed++ });
  return { api, changed: () => changed };
}

describe("Accounts", () => {
  it("the active account is always on; others start switched off", async () => {
    setup();
    const active = await screen.findByTestId("account-tom");
    expect(active.textContent).toContain("always on");
    expect(within(active).queryByRole("checkbox")).toBeNull();
    const work = screen.getByRole("checkbox", { name: "Sync tom-work" }) as HTMLInputElement;
    expect(work.checked).toBe(false);
  });

  it("switching an account on enables it and lists its orgs", async () => {
    const { api, changed } = setup();
    await fireEvent.click(await screen.findByRole("checkbox", { name: "Sync tom-work" }));
    await waitFor(() => expect(api.accountCalls).toEqual([["enable", "tom-work"]]));
    expect(api.calls.refreshOrgs).toBe(1);
    await waitFor(() => expect((screen.getByRole("checkbox", { name: "Sync tom-work" }) as HTMLInputElement).checked).toBe(true));
    await waitFor(() => expect(changed()).toBe(1));
  });

  it("an org can be handed to another account", async () => {
    const { api } = setup();
    await fireEvent.change(await screen.findByLabelText("Account for corp"), { target: { value: "tom" } });
    await waitFor(() => expect(api.accountCalls).toEqual([["org", "corp", "tom"]]));
    await waitFor(() => expect(screen.getByTestId("settings-accounts").querySelector('[data-org="corp"] select')).toBeTruthy());
  });

  it("with one account there is no switch and no owner list", async () => {
    const api = mockApi();
    api.accounts = [{ login: "tom", active: true, enabled: false, signed_in: true, orgs: [] }];
    render(Accounts, { api });
    await screen.findByTestId("account-tom");
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(screen.queryByText("Org owners")).toBeNull();
  });
});
