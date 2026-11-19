// U5 (#65): the central keymap and its help overlay, in jsdom.
import { render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import KeymapHelp from "./KeymapHelp.svelte";
import {
  KEYMAP,
  KeymapError,
  SEQUENCE_TIMEOUT_MS,
  createKeymap,
  detectPlatform,
  helpRows,
  type Binding,
  type Keymap,
  type Platform,
} from "./keymap";

function press(target: EventTarget, key: string, init: KeyboardEventInit = {}) {
  const e = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(e);
  return e;
}

/** A keymap attached to document with a spy registered on every binding. */
function setup(platform: Platform, table: readonly Binding[] = KEYMAP) {
  const km = createKeymap({ platform, table });
  const detach = km.attach(document);
  const spies: Record<string, ReturnType<typeof vi.fn<(e: KeyboardEvent) => void>>> = {};
  for (const b of table) {
    spies[b.id] = vi.fn();
    km.register(b.id, spies[b.id]);
  }
  const fired = () => Object.keys(spies).filter((id) => spies[id].mock.calls.length > 0);
  return { km, detach, spies, fired };
}

let current: { km: Keymap; detach: () => void } | null = null;
afterEach(() => {
  current?.detach();
  current?.km.dispose();
  current = null;
  vi.useRealTimers();
  document.body.innerHTML = "";
});
function mk(platform: Platform, table?: readonly Binding[]) {
  const s = setup(platform, table);
  current = s;
  return s;
}

// --- U5 clause 1 (#65): dispatches j, k, Enter, slash, g i (timeout) and Cmd/Ctrl+K; ignores inputs ---
describe("U5 clause 1 (#65): keymap dispatch", () => {
  beforeEach(() => vi.useFakeTimers());

  it("clause 1: j, k, Enter and slash each fire their own binding", () => {
    const { spies, fired } = mk("other");
    press(document.body, "j");
    expect(fired()).toEqual(["list.next"]);
    press(document.body, "k");
    press(document.body, "Enter");
    press(document.body, "/");
    expect(spies["list.prev"]).toHaveBeenCalledTimes(1);
    expect(spies["list.open"]).toHaveBeenCalledTimes(1);
    expect(spies["search.focus"]).toHaveBeenCalledTimes(1);
    expect(spies["list.next"]).toHaveBeenCalledTimes(1);
  });

  it("clause 1: a matched key with a handler is preventDefault-ed", () => {
    mk("other");
    expect(press(document.body, "/").defaultPrevented).toBe(true);
    expect(press(document.body, "x").defaultPrevented).toBe(false);
  });

  it("clause 1: g then i fires go.inbox; i alone does not", () => {
    const { spies, fired } = mk("other");
    press(document.body, "i");
    expect(fired()).toEqual([]);
    press(document.body, "g");
    expect(fired()).toEqual([]);
    press(document.body, "i");
    expect(spies["go.inbox"]).toHaveBeenCalledTimes(1);
  });

  it("clause 1: the g i timeout resets the pending g", () => {
    const { km, spies } = mk("other");
    press(document.body, "g");
    expect(km.pending).toBe(true);
    vi.advanceTimersByTime(SEQUENCE_TIMEOUT_MS + 1);
    expect(km.pending).toBe(false);
    press(document.body, "i");
    expect(spies["go.inbox"]).not.toHaveBeenCalled();
    // Within the timeout it still works.
    press(document.body, "g");
    vi.advanceTimersByTime(SEQUENCE_TIMEOUT_MS - 50);
    press(document.body, "i");
    expect(spies["go.inbox"]).toHaveBeenCalledTimes(1);
  });

  it("clause 1: a different second key cancels g and is handled as a normal key", () => {
    const { km, spies } = mk("other");
    press(document.body, "g");
    press(document.body, "j");
    expect(spies["list.next"]).toHaveBeenCalledTimes(1);
    expect(km.pending).toBe(false);
    press(document.body, "i");
    expect(spies["go.inbox"]).not.toHaveBeenCalled();
  });

  it("clause 1: Cmd+K opens the palette on macOS and Ctrl+K does not", () => {
    const { spies } = mk("mac");
    press(document.body, "k", { ctrlKey: true });
    expect(spies["palette.open"]).not.toHaveBeenCalled();
    press(document.body, "k", { metaKey: true });
    expect(spies["palette.open"]).toHaveBeenCalledTimes(1);
    expect(spies["list.prev"]).not.toHaveBeenCalled();
  });

  it("clause 1: Ctrl+K opens the palette elsewhere and Cmd+K does not", () => {
    const { spies } = mk("other");
    press(document.body, "k", { metaKey: true });
    expect(spies["palette.open"]).not.toHaveBeenCalled();
    press(document.body, "k", { ctrlKey: true });
    expect(spies["palette.open"]).toHaveBeenCalledTimes(1);
    expect(spies["list.prev"]).not.toHaveBeenCalled();
  });

  it("clause 1: detectPlatform is the one injectable platform check", () => {
    expect(detectPlatform({ platform: "MacIntel" })).toBe("mac");
    expect(detectPlatform({ platform: "", userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)" })).toBe("mac");
    expect(detectPlatform({ platform: "Win32" })).toBe("other");
    expect(detectPlatform({ platform: "Linux x86_64" })).toBe("other");
    expect(createKeymap({ platform: "mac" }).helpRows().find((r) => r.id === "palette.open")?.keys).toEqual(["⌘K"]);
    expect(createKeymap({ platform: "other" }).helpRows().find((r) => r.id === "palette.open")?.keys).toEqual([
      "Ctrl+K",
    ]);
  });

  it("clause 1: modifier combos do not trigger plain-key bindings", () => {
    const { fired } = mk("other");
    press(document.body, "j", { ctrlKey: true });
    press(document.body, "k", { altKey: true });
    press(document.body, "J", { shiftKey: true });
    press(document.body, "Enter", { shiftKey: true });
    press(document.body, "Enter", { metaKey: true });
    press(document.body, "/", { ctrlKey: true });
    press(document.body, "g", { ctrlKey: true });
    press(document.body, "i");
    expect(fired()).toEqual([]);
  });

  it("clause 1: key repeat and IME composition are ignored", () => {
    const { fired } = mk("other");
    press(document.body, "j", { repeat: true });
    press(document.body, "j", { isComposing: true });
    press(document.body, "k", { keyCode: 229 });
    expect(fired()).toEqual([]);
  });

  it("clause 1: keys typed into input, textarea, select and contenteditable are ignored", () => {
    const { km, fired } = mk("other");
    document.body.innerHTML = `
      <input id="in" /><textarea id="ta"></textarea><select id="sel"><option>a</option></select>
      <div contenteditable="true" id="ce"><span id="inner">x</span></div>
      <div contenteditable="false" id="ro">y</div>`;
    for (const id of ["in", "ta", "sel", "ce", "inner"]) {
      const el = document.getElementById(id)!;
      for (const key of ["j", "k", "Enter", "/"]) press(el, key);
      press(el, "k", { ctrlKey: true });
      press(el, "g");
      expect(km.pending).toBe(false);
      press(el, "i");
    }
    expect(fired()).toEqual([]);
    // A non-editable element still dispatches.
    press(document.getElementById("ro")!, "j");
    expect(fired()).toEqual(["list.next"]);
  });

  it("clause 1: duplicate bindings and handlers are refused with a typed KeymapError", () => {
    const dup: Binding[] = [...KEYMAP, { id: "other.next", keys: [{ key: "j" }], description: "dup" }];
    expect(() => createKeymap({ platform: "other", table: dup })).toThrow(KeymapError);
    try {
      createKeymap({ platform: "other", table: dup });
    } catch (e) {
      expect((e as KeymapError).code).toBe("DUPLICATE_BINDING");
    }
    const km = createKeymap({ platform: "other" });
    km.register("list.next", () => {});
    expect(() => km.register("list.next", () => {})).toThrow(expect.objectContaining({ code: "DUPLICATE_HANDLER" }));
    expect(() => km.register("nope", () => {})).toThrow(expect.objectContaining({ code: "UNKNOWN_BINDING" }));
  });
});

// --- U5 clause 2 (#65): help overlay lists exactly the table's bindings; adding one adds a row ---
describe("U5 clause 2 (#65): help overlay from the keymap table", () => {
  const rowsIn = () => within(screen.getByTestId("keymap-help-rows")).getAllByRole("listitem");

  it("clause 2: the overlay lists exactly the bindings in the keymap table", () => {
    const km = createKeymap({ platform: "mac" });
    render(KeymapHelp, { rows: km.helpRows() });
    expect(screen.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeTruthy();
    const items = rowsIn();
    expect(items.map((li) => li.getAttribute("data-binding"))).toEqual(KEYMAP.map((b) => b.id));
    for (const [i, b] of KEYMAP.entries()) expect(items[i].textContent).toContain(b.description);
    const kbd = (id: string) =>
      Array.from(items.find((li) => li.dataset.binding === id)!.querySelectorAll("kbd")).map((k) => k.textContent);
    expect(kbd("list.next")).toEqual(["j"]);
    expect(kbd("list.prev")).toEqual(["k"]);
    expect(kbd("list.open")).toEqual(["↵"]);
    expect(kbd("search.focus")).toEqual(["/"]);
    expect(kbd("go.inbox")).toEqual(["g", "i"]);
    expect(kbd("palette.open")).toEqual(["⌘K"]);
  });

  it("clause 2: adding a binding to the table adds a help row (no separate list)", () => {
    const extra: Binding = { id: "go.waiting", keys: [{ key: "g" }, { key: "w" }], description: "Go to waiting" };
    const table = [...KEYMAP, extra];
    render(KeymapHelp, { rows: helpRows(table, "other") });
    const items = rowsIn();
    expect(items).toHaveLength(KEYMAP.length + 1);
    expect(items.at(-1)!.dataset.binding).toBe("go.waiting");
    expect(items.at(-1)!.textContent).toContain("Go to waiting");
    // The same table drives dispatch: the new binding fires.
    vi.useFakeTimers();
    const { spies } = mk("other", table);
    press(document.body, "g");
    press(document.body, "w");
    expect(spies["go.waiting"]).toHaveBeenCalledTimes(1);
  });

  it("clause 2: removing a binding from the table removes its help row", () => {
    const table = KEYMAP.filter((b) => b.id !== "search.focus");
    render(KeymapHelp, { rows: createKeymap({ platform: "other", table }).helpRows() });
    expect(rowsIn().map((li) => li.dataset.binding)).toEqual(table.map((b) => b.id));
  });
});

// --- U5 clause 3 (#65): register returns an unregister function; an unregistered handler never fires ---
describe("U5 clause 3 (#65): register and unregister", () => {
  it("clause 3: register returns an unregister function and the handler then never fires", () => {
    const km = createKeymap({ platform: "other" });
    current = { km, detach: km.attach(document) };
    const h = vi.fn();
    const off = km.register("list.next", h);
    expect(typeof off).toBe("function");
    press(document.body, "j");
    expect(h).toHaveBeenCalledTimes(1);
    off();
    press(document.body, "j");
    press(document.body, "j");
    expect(h).toHaveBeenCalledTimes(1);
    // Unregistered key is not swallowed.
    expect(press(document.body, "j").defaultPrevented).toBe(false);
  });

  it("clause 3: an unregistered sequence handler never fires and the id can be re-registered", () => {
    vi.useFakeTimers();
    const km = createKeymap({ platform: "mac" });
    current = { km, detach: km.attach(document) };
    const first = vi.fn();
    const off = km.register("go.inbox", first);
    off();
    press(document.body, "g");
    press(document.body, "i");
    expect(first).not.toHaveBeenCalled();
    const second = vi.fn();
    km.register("go.inbox", second);
    press(document.body, "g");
    press(document.body, "i");
    expect(second).toHaveBeenCalledTimes(1);
    expect(first).not.toHaveBeenCalled();
  });

  it("clause 3: a stale unregister does not remove a newer handler", () => {
    const km = createKeymap({ platform: "other" });
    current = { km, detach: km.attach(document) };
    const old = vi.fn();
    const off = km.register("palette.open", old);
    off();
    const fresh = vi.fn();
    km.register("palette.open", fresh);
    off(); // second call of the stale unregister is a no-op
    press(document.body, "k", { ctrlKey: true });
    expect(fresh).toHaveBeenCalledTimes(1);
    expect(old).not.toHaveBeenCalled();
  });

  it("clause 3: detach stops all dispatch", () => {
    const km = createKeymap({ platform: "other" });
    const h = vi.fn();
    km.register("list.prev", h);
    const detach = km.attach(document);
    detach();
    press(document.body, "k");
    expect(h).not.toHaveBeenCalled();
    km.dispose();
  });
});
