// U23, U24: row keys dispatch their actions through the central keymap.
import { afterEach, describe, expect, it, vi } from "vitest";
import { createRowKeymap, registerRowKeys, type RowKeyActions } from "./rowKeys";
import type { Keymap } from "./keymap";

function press(key: string, init: KeyboardEventInit = {}) {
  document.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }));
}

let cleanup: (() => void) | null = null;
afterEach(() => cleanup?.());

function setup(selected = false, platform: "mac" | "other" = "other") {
  const a = {
    done: vi.fn(), doneSelected: vi.fn(), snooze: vi.fn(), pin: vi.fn(), open: vi.fn(), wait: vi.fn(),
    toggleSelect: vi.fn(), hasSelection: () => selected, openWaiting: vi.fn(), prevTab: vi.fn(),
    nextTab: vi.fn(), undo: vi.fn(), openHelp: vi.fn(), switchWorkspace: vi.fn(),
  } satisfies RowKeyActions;
  const km: Keymap = createRowKeymap({ platform });
  const detach = km.attach(document);
  registerRowKeys(km, a);
  cleanup = () => { detach(); km.dispose(); };
  return { a, km };
}

describe("row keys", () => {
  it("e s p o w run row actions", () => {
    const { a } = setup();
    for (const k of ["e", "s", "p", "o", "w"]) press(k);
    expect(a.done).toHaveBeenCalledTimes(1);
    expect(a.snooze).toHaveBeenCalledTimes(1);
    expect(a.pin).toHaveBeenCalledTimes(1);
    expect(a.open).toHaveBeenCalledTimes(1);
    expect(a.wait).toHaveBeenCalledTimes(1);
    expect(a.doneSelected).not.toHaveBeenCalled();
  });

  it("x toggles selection; e with a selection marks all done", () => {
    const { a } = setup(true);
    press("x");
    press("e");
    expect(a.toggleSelect).toHaveBeenCalledTimes(1);
    expect(a.doneSelected).toHaveBeenCalledTimes(1);
    expect(a.done).not.toHaveBeenCalled();
  });

  it("g w opens Waiting, [ ] cycle tabs, ? opens help", () => {
    const { a } = setup();
    press("g"); press("w");
    press("["); press("]"); press("?", { shiftKey: true });
    expect(a.openWaiting).toHaveBeenCalledTimes(1);
    expect(a.wait).not.toHaveBeenCalled();
    expect(a.prevTab).toHaveBeenCalledTimes(1);
    expect(a.nextTab).toHaveBeenCalledTimes(1);
    expect(a.openHelp).toHaveBeenCalledTimes(1);
  });

  it("Ctrl Z (or Cmd Z on mac) undoes", () => {
    const o = setup(false, "other");
    press("z", { ctrlKey: true });
    expect(o.a.undo).toHaveBeenCalledTimes(1);
    cleanup?.();
    const m = setup(false, "mac");
    press("z", { metaKey: true });
    press("z", { ctrlKey: true });
    expect(m.a.undo).toHaveBeenCalledTimes(1);
  });

  it("g 1 to g 9 switch workspace", () => {
    const { a } = setup();
    for (let n = 1; n <= 9; n++) { press("g"); press(String(n)); }
    expect(a.switchWorkspace.mock.calls.map((c) => c[0])).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]);
  });

  it("ignores keys typed into inputs", () => {
    const { a } = setup();
    const input = document.createElement("input");
    document.body.appendChild(input);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "e", bubbles: true, cancelable: true }));
    input.remove();
    expect(a.done).not.toHaveBeenCalled();
  });
});
