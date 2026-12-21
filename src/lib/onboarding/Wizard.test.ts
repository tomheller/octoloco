// U7: the first-run wizard.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Wizard from "./Wizard.svelte";

const next = () => fireEvent.click(screen.getByRole("button", { name: "Next" }));

describe("U7: first-run wizard", () => {
  it("clause 1: shows four steps, starting at the gh check", () => {
    render(Wizard, {});
    const items = screen.getByTestId("wizard-steps").querySelectorAll("li");
    expect(Array.from(items).map((li) => li.dataset.step)).toEqual(["gh", "orgs", "clones", "sync"]);
    expect(screen.getByTestId("wizard-body").dataset.step).toBe("gh");
    expect((screen.getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("clause 2: the clone step lists scanned folders with matched counts", async () => {
    render(Wizard, {
      ghOk: true,
      orgs: [{ login: "acme", enabled: true }],
      folders: [
        { path: "/home/tom/src", matched: 3 },
        { path: "/home/tom/work", matched: 1 },
      ],
    });
    await next();
    await next();
    expect(screen.getByTestId("wizard-body").dataset.step).toBe("clones");
    const rows = screen.getAllByTestId("clone-folder");
    expect(rows).toHaveLength(2);
    expect(rows[0].textContent).toContain("/home/tom/src");
    expect(rows[0].textContent).toContain("3 repos matched");
    expect(rows[1].textContent).toContain("1 repo matched");
  });

  it("clause 3: finishing the wizard leads to the inbox", async () => {
    let finished = 0;
    render(Wizard, {
      ghOk: true,
      orgs: [{ login: "acme", enabled: true }],
      syncDone: true,
      onfinish: () => finished++,
    });
    await next();
    await next();
    await next();
    expect(screen.getByTestId("wizard-body").dataset.step).toBe("sync");
    await fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    expect(finished).toBe(1);
  });
});

describe("first sync progress", () => {
  it("shows a progress bar from the running sync's counts", async () => {
    const { fireEvent, render, screen } = await import("@testing-library/svelte");
    const W = (await import("./Wizard.svelte")).default;
    render(W, { ghOk: true, orgs: [{ login: "acme", enabled: true }], syncProgress: { done: 1, total: 4 } });
    for (let i = 0; i < 3; i++) await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("progressbar", { name: "First sync" }).getAttribute("aria-valuenow")).toBe("25");
  });
});

describe("wizard code root and clones", () => {
  it("the clones step shows the code root and saves an edited one", async () => {
    const { fireEvent, render, screen } = await import("@testing-library/svelte");
    const W = (await import("./Wizard.svelte")).default;
    const saved: string[] = [];
    render(W, { ghOk: true, orgs: [{ login: "acme", enabled: true }], codeRoot: "~/code", onroot: (r: string) => saved.push(r) });
    for (let i = 0; i < 2; i++) await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByTestId("wizard-root-hint").textContent).toContain("~/code/<org>/<repo>");
    await fireEvent.change(screen.getByLabelText("Code root"), { target: { value: " /src " } });
    expect(saved).toEqual(["/src"]);
  });

  it("after the first sync it offers to clone the repos with open PRs, and shows progress", async () => {
    const { fireEvent, render, screen } = await import("@testing-library/svelte");
    const W = (await import("./Wizard.svelte")).default;
    let cloned = 0;
    const { rerender } = render(W, { ghOk: true, orgs: [{ login: "acme", enabled: true }], syncDone: true, pendingClones: 3, onclonepending: () => cloned++ });
    for (let i = 0; i < 3; i++) await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByTestId("wizard-clones").textContent).toContain("3 repos with open PRs are not cloned yet");
    await fireEvent.click(screen.getByTestId("wizard-clone-them"));
    expect(cloned).toBe(1);
    await rerender({ cloneProgress: { done: 1, total: 3 } });
    expect(screen.getByTestId("wizard-clones").textContent).toContain("Cloned 1 of 3");
  });

  it("nothing to clone: no clone prompt", async () => {
    const { fireEvent, render, screen } = await import("@testing-library/svelte");
    const W = (await import("./Wizard.svelte")).default;
    render(W, { ghOk: true, orgs: [{ login: "acme", enabled: true }], syncDone: true, pendingClones: 0 });
    for (let i = 0; i < 3; i++) await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.queryByTestId("wizard-clones")).toBeNull();
  });
});

describe("wizard clone failures", () => {
  it("lists what failed with a reason each, says why it stopped, and retries (over SSH, and over HTTPS when asked)", async () => {
    const { fireEvent, render, screen } = await import("@testing-library/svelte");
    const W = (await import("./Wizard.svelte")).default;
    const retries: boolean[] = [];
    render(W, {
      ghOk: true,
      orgs: [{ login: "acme", enabled: true }],
      syncDone: true,
      pendingClones: 2,
      cloneFailed: [{ name: "acme/api", reason: "git has no credentials for GitHub." }],
      cloneStopped: "Clone all stopped: git has no credentials for GitHub.",
      onretryfailed: (ssh: boolean) => retries.push(ssh),
    });
    for (let i = 0; i < 3; i++) await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    const box = screen.getByTestId("wizard-clone-summary");
    expect(box.textContent).toContain("1 clone failed.");
    expect(box.textContent).toContain("acme/api");
    expect(box.textContent).toContain("Clone all stopped");
    await fireEvent.click(screen.getByTestId("wizard-retry-failed"));
    await fireEvent.click(screen.getByTestId("wizard-retry-https"));
    expect(retries).toEqual([true, false]);
    // Finishing is still possible: failures never block the wizard.
    expect(screen.getByRole("button", { name: "Finish" })).toBeTruthy();
  });
});

describe("wizard accounts", () => {
  const two = [
    { login: "tom", active: true, enabled: false, signed_in: true, orgs: ["acme"] },
    { login: "tom-work", active: false, enabled: false, signed_in: true, orgs: ["corp"] },
  ];
  it("with two accounts the orgs step offers a switch for the extra one and labels each org's owner", async () => {
    const { fireEvent, render, screen } = await import("@testing-library/svelte");
    const W = (await import("./Wizard.svelte")).default;
    const got: Array<[string, boolean]> = [];
    render(W, { ghOk: true, accounts: two, orgs: [{ login: "acme", enabled: true }, { login: "corp", enabled: false }], onaccount: (l: string, on: boolean) => got.push([l, on]) });
    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByTestId("wizard-accounts").textContent).toContain("always on");
    expect(screen.getAllByTestId("org-account").map((e) => e.textContent)).toEqual(["tom", "tom-work"]);
    await fireEvent.click(screen.getByRole("checkbox", { name: /Sync tom-work/ }));
    expect(got).toEqual([["tom-work", true]]);
  });
  it("with one account nothing about accounts shows", async () => {
    const { fireEvent, render, screen } = await import("@testing-library/svelte");
    const W = (await import("./Wizard.svelte")).default;
    render(W, { ghOk: true, accounts: [two[0]], orgs: [{ login: "acme", enabled: true }] });
    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.queryByTestId("wizard-accounts")).toBeNull();
    expect(screen.queryByTestId("org-account")).toBeNull();
  });
});
