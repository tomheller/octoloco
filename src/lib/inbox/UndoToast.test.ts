// U25: the 6 second undo toast restores the prior disposition.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { UndoToken_Serialize } from "../bindings";
import UndoToast from "./UndoToast.svelte";

const token: UndoToken_Serialize = {
  pr_id: "PR_A",
  disposition: "INBOX",
  pinned: false,
  done_at: null,
  snoozed_until: null,
  handled_until: null,
};

afterEach(() => vi.useRealTimers());

function setup(undo = vi.fn(async () => ({ ok: { ...token } }))) {
  const onundone = vi.fn();
  const ondismiss = vi.fn();
  render(UndoToast, { message: "Marked done.", token, api: { undo } as never, onundone, ondismiss });
  return { undo, onundone, ondismiss };
}

describe("U25: undo toast", () => {
  it("shows for 6 seconds, then goes away", async () => {
    vi.useFakeTimers();
    const { ondismiss } = setup();
    expect(screen.getByTestId("undo-toast").textContent).toContain("Marked done.");
    await vi.advanceTimersByTimeAsync(5999);
    expect(screen.queryByTestId("undo-toast")).not.toBeNull();
    expect(ondismiss).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(screen.queryByTestId("undo-toast")).toBeNull();
    expect(ondismiss).toHaveBeenCalledTimes(1);
  });

  it("undo passes the token to the restore command and closes the toast", async () => {
    const { undo, onundone } = setup();
    await fireEvent.click(screen.getByTestId("undo"));
    await waitFor(() => expect(undo).toHaveBeenCalledWith(token));
    await waitFor(() => expect(screen.queryByTestId("undo-toast")).toBeNull());
    expect(onundone).toHaveBeenCalledTimes(1);
  });

  it("keeps the toast and says so when the restore fails", async () => {
    const { onundone } = setup(vi.fn(async () => ({ error: { code: "X" } })) as never);
    await fireEvent.click(screen.getByTestId("undo"));
    await screen.findByRole("alert");
    expect(screen.getByTestId("undo-toast")).toBeTruthy();
    expect(onundone).not.toHaveBeenCalled();
  });
});
