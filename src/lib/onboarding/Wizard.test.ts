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
