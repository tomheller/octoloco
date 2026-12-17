// U21: focused review session, local and ephemeral.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { inboxRow } from "./fixtures";
import ReviewSession from "./ReviewSession.svelte";

const A = inboxRow({ node_id: "PR_A", number: 1, title: "Alpha" });
const B = inboxRow({ node_id: "PR_B", number: 2, title: "Beta" });
const C = inboxRow({ node_id: "PR_C", number: 3, title: "Gamma" });
const W = inboxRow({ node_id: "PR_W", number: 4, title: "Waiting one", bucket: "WAITING" });

function setup(onselect = vi.fn()) {
  render(ReviewSession, { rows: [A, B, C, W], onselect });
  return onselect;
}
const pick = (n: string) => fireEvent.click(screen.getByLabelText(new RegExp(n)));
const click = (n: string) => fireEvent.click(screen.getByRole("button", { name: n }));

describe("ReviewSession", () => {
  it("starting a session records the selected Needs-me PRs as the queue", async () => {
    setup();
    expect(screen.queryByLabelText(/Waiting one/)).toBeNull();
    await pick("Alpha");
    await pick("Gamma");
    await click("Start session");
    expect(screen.getByTestId("session-position").textContent).toBe("1 of 2");
    expect(screen.getByTestId("session-current").textContent).toContain("Alpha");
  });

  it("navigation selects only PRs in the queue", async () => {
    const onselect = setup();
    await pick("Alpha");
    await pick("Gamma");
    await click("Start session");
    await click("Next");
    expect(screen.getByTestId("session-current").textContent).toContain("Gamma");
    expect(onselect.mock.calls.map((c) => c[0])).toEqual(["PR_A", "PR_C"]);
    expect((screen.getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(true);
    await click("Previous");
    expect(onselect.mock.calls.map((c) => c[0])).toEqual(["PR_A", "PR_C", "PR_A"]);
  });

  it("ending a session shows completed and skipped counts", async () => {
    setup();
    await pick("Alpha");
    await pick("Beta");
    await pick("Gamma");
    await click("Start session");
    await click("Done");
    await click("Skip");
    await click("Done");
    await click("End session");
    expect(screen.getByTestId("session-completed").textContent).toBe("Completed: 2");
    expect(screen.getByTestId("session-skipped").textContent).toBe("Skipped: 1");
  });

  it("unmarked PRs count as neither completed nor skipped", async () => {
    setup();
    await pick("Alpha");
    await pick("Beta");
    await click("Start session");
    await click("Skip");
    await click("End session");
    expect(screen.getByTestId("session-completed").textContent).toBe("Completed: 0");
    expect(screen.getByTestId("session-skipped").textContent).toBe("Skipped: 1");
  });

  it("an empty selection cannot start a session", async () => {
    const onselect = setup();
    const start = screen.getByRole("button", { name: "Start session" }) as HTMLButtonElement;
    expect(start.disabled).toBe(true);
    await fireEvent.click(start);
    expect(screen.queryByTestId("session-position")).toBeNull();
    expect(onselect).not.toHaveBeenCalled();
  });

  it("makes no GitHub or network calls", async () => {
    const fetchSpy = vi.fn();
    vi.stubGlobal("fetch", fetchSpy);
    setup();
    await pick("Alpha");
    await click("Start session");
    await click("Done");
    await click("End session");
    expect(fetchSpy).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });

  it("Select all picks every Needs-me PR, Clear empties it, and the count follows", async () => {
    setup();
    expect(screen.getByTestId("session-picked").textContent).toBe("0 of 3 selected");
    await click("Select all");
    expect(screen.getByTestId("session-picked").textContent).toBe("3 of 3 selected");
    await click("Clear");
    expect(screen.getByTestId("session-picked").textContent).toBe("0 of 3 selected");
  });
});
