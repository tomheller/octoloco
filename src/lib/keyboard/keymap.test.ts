// U5 (#65): the central keymap and its help overlay, in jsdom.
import { render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import KeymapHelp from "./KeymapHelp.svelte";
import { openOverlay } from "./overlayFocus";
import {
  KEYMAP,
  KeymapError,
  SEQUENCE_TIMEOUT_MS,
  createKeymap,
  detectPlatform,
  helpRows,
  matchesChord,
  targetKind,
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
    const help = render(KeymapHelp, { rows: helpRows(table, "other") });
    const items = rowsIn();
    expect(items).toHaveLength(KEYMAP.length + 1);
    expect(items.at(-1)!.dataset.binding).toBe("go.waiting");
    expect(items.at(-1)!.textContent).toContain("Go to waiting");
    // The same table drives dispatch: the new binding fires (once the modal help is gone).
    help.unmount();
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

// --- U5 clause 1 (#70): Enter on a focused button, link or summary is left alone; role=textbox is ignored like an input ---
// Decision: on a button/link/summary the keymap does NOT call the Enter
// handler and does NOT preventDefault (the browser activates the element).
// Only Enter is passed through: j, k and "/" still dispatch with a button or
// link focused. Space is not bound, so it is never intercepted.
describe("U5 clause 1 (#70): buttons, links, summary and role=textbox", () => {
  beforeEach(() => vi.useFakeTimers());

  function dom() {
    document.body.innerHTML = `
      <button id="btn">Go<span id="btn-inner">!</span></button>
      <a id="link" href="#x">link</a>
      <details><summary id="sum">more</summary><p>body</p></details>
      <div id="rbtn" role="button" tabindex="0">aria button</div>
      <span id="rlink" role="link" tabindex="0">aria link</span>
      <div id="tb" role="textbox" tabindex="0"><p><span id="tb-inner" tabindex="-1">x</span></p></div>
      <div id="plain" tabindex="0">plain</div>
      <a id="anchor-no-href" tabindex="0">no href</a>`;
    return (id: string) => document.getElementById(id)! as HTMLElement;
  }

  it("clause 1: targetKind is a pure classification of the element", () => {
    const $ = dom();
    for (const id of ["btn", "btn-inner", "link", "sum", "rbtn", "rlink"]) expect(targetKind($(id))).toBe("activatable");
    for (const id of ["tb", "tb-inner"]) expect(targetKind($(id))).toBe("text-entry");
    const input = document.createElement("input");
    const ce = document.createElement("div");
    ce.setAttribute("contenteditable", "true");
    expect(targetKind(input)).toBe("text-entry");
    expect(targetKind(ce)).toBe("text-entry");
    expect(targetKind($("plain"))).toBe("other");
    expect(targetKind($("anchor-no-href"))).toBe("other");
    expect(targetKind(document.body)).toBe("other");
    expect(targetKind(document)).toBe("other");
    expect(targetKind(null)).toBe("other");
    // Pure: classifying does not touch focus or the DOM.
    const before = document.body.innerHTML;
    targetKind($("btn"));
    expect(document.body.innerHTML).toBe(before);
    expect(document.activeElement).toBe(document.body);
  });

  it("clause 1: Enter on a focused button, link or summary is not handled and not preventDefault-ed", () => {
    const $ = dom();
    const { spies } = mk("other");
    for (const id of ["btn", "link", "sum", "rbtn", "rlink"]) {
      $(id).focus();
      expect(document.activeElement).toBe($(id));
      const e = press(document.activeElement!, "Enter");
      expect(e.defaultPrevented, id).toBe(false);
    }
    // A keydown from a child of the button (e.g. dispatched on inner content) too.
    expect(press($("btn-inner"), "Enter").defaultPrevented).toBe(false);
    expect(spies["list.open"]).not.toHaveBeenCalled();
    // Enter elsewhere still opens the item.
    $("plain").focus();
    expect(press(document.activeElement!, "Enter").defaultPrevented).toBe(true);
    expect(spies["list.open"]).toHaveBeenCalledTimes(1);
  });

  it("clause 1: with a button or link focused, only Enter is passed through; j, k and slash still fire", () => {
    const $ = dom();
    const { spies } = mk("other");
    $("btn").focus();
    press(document.activeElement!, "j");
    $("link").focus();
    press(document.activeElement!, "k");
    expect(press(document.activeElement!, "/").defaultPrevented).toBe(true);
    expect(spies["list.next"]).toHaveBeenCalledTimes(1);
    expect(spies["list.prev"]).toHaveBeenCalledTimes(1);
    expect(spies["search.focus"]).toHaveBeenCalledTimes(1);
    // Space is not bound: never intercepted.
    expect(press(document.activeElement!, " ").defaultPrevented).toBe(false);
  });

  it("clause 1: Enter on a focused button cancels a pending g sequence", () => {
    const $ = dom();
    const { km, fired } = mk("other");
    press(document.body, "g");
    expect(km.pending).toBe(true);
    $("btn").focus();
    press(document.activeElement!, "Enter");
    expect(km.pending).toBe(false);
    press(document.body, "i");
    expect(fired()).toEqual([]);
  });

  it("clause 1: a role=textbox element that is not contenteditable is ignored like an input, for j and every binding", () => {
    const $ = dom();
    const { km, fired } = mk("other");
    expect($("tb").hasAttribute("contenteditable")).toBe(false);
    $("tb").focus();
    for (const key of ["j", "k", "Enter", "/"]) expect(press(document.activeElement!, key).defaultPrevented).toBe(false);
    press(document.activeElement!, "k", { ctrlKey: true });
    press(document.activeElement!, "g");
    expect(km.pending).toBe(false);
    press(document.activeElement!, "i");
    expect(fired()).toEqual([]);
  });

  it("clause 1: elements nested inside a role=textbox are ignored too", () => {
    const $ = dom();
    const { km, fired } = mk("mac");
    $("tb-inner").focus();
    expect(document.activeElement).toBe($("tb-inner"));
    for (const key of ["j", "k", "Enter", "/"]) press(document.activeElement!, key);
    press(document.activeElement!, "k", { metaKey: true });
    press(document.activeElement!, "g");
    expect(km.pending).toBe(false);
    expect(fired()).toEqual([]);
    // Outside the textbox, j fires again.
    press($("plain"), "j");
    expect(fired()).toEqual(["list.next"]);
  });
});

// --- U5 clause 2 (#70): Ctrl+Shift+K and Cmd+Shift+K do not open the palette binding ---
describe("U5 clause 2 (#70): Shift blocks mod+K", () => {
  for (const platform of ["mac", "other"] as const) {
    it(`clause 2: Ctrl+Shift+K and Cmd+Shift+K do not fire palette.open (forced platform ${platform})`, () => {
      const { spies, fired } = mk(platform);
      for (const mods of [
        { ctrlKey: true, shiftKey: true },
        { metaKey: true, shiftKey: true },
      ]) {
        // With Shift held, event.key is usually "K"; some layouts report "k".
        for (const key of ["K", "k"]) {
          const e = press(document.body, key, mods);
          expect(e.defaultPrevented).toBe(false);
          expect(matchesChord(e, { key: "k", mod: true }, platform)).toBe(false);
        }
      }
      expect(spies["palette.open"]).not.toHaveBeenCalled();
      expect(fired()).toEqual([]);
      // The unshifted chord still works on this platform.
      press(document.body, "k", platform === "mac" ? { metaKey: true } : { ctrlKey: true });
      expect(spies["palette.open"]).toHaveBeenCalledTimes(1);
    });
  }
});

// --- U5 clause 3 (#70): help overlay closes on Escape, focuses the dialog on open, restores focus on close ---
describe("U5 clause 3 (#70): help overlay keyboard and focus", () => {
  const rows = () => createKeymap({ platform: "other" }).helpRows();
  const escape = (target: EventTarget = document.activeElement ?? document.body) => press(target, "Escape");
  function opener() {
    const b = document.createElement("button");
    b.textContent = "?";
    document.body.appendChild(b);
    b.focus();
    expect(document.activeElement).toBe(b);
    return b;
  }

  it("clause 3: opening moves focus into the dialog; Escape closes; closing returns focus to the opener", async () => {
    const btn = opener();
    const onclose = vi.fn();
    const { rerender } = render(KeymapHelp, { rows: rows(), open: true, onclose });
    const dialog = screen.getByRole("dialog", { name: "Keyboard shortcuts" });
    expect(document.activeElement).toBe(dialog);
    const e = escape();
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(e.defaultPrevented).toBe(true);
    await rerender({ open: false });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(btn);
  });

  it("clause 3: Escape only closes while open", async () => {
    opener();
    const onclose = vi.fn();
    const { rerender } = render(KeymapHelp, { rows: rows(), open: false, onclose });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(escape().defaultPrevented).toBe(false);
    expect(onclose).not.toHaveBeenCalled();
    await rerender({ open: true });
    escape();
    expect(onclose).toHaveBeenCalledTimes(1);
    await rerender({ open: false });
    escape();
    escape();
    expect(onclose).toHaveBeenCalledTimes(1);
    // Other keys never close it.
    await rerender({ open: true });
    press(document.activeElement!, "j");
    press(document.activeElement!, "Enter");
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("clause 3: unmounting the open overlay also returns focus to the opener", () => {
    const btn = opener();
    const { unmount } = render(KeymapHelp, { rows: rows() });
    expect(document.activeElement).toBe(screen.getByRole("dialog"));
    unmount();
    expect(document.activeElement).toBe(btn);
  });

  it("clause 3: an opener removed from the DOM falls back safely to the body without throwing", async () => {
    const btn = opener();
    const { rerender } = render(KeymapHelp, { rows: rows(), open: true });
    expect(document.activeElement).toBe(screen.getByRole("dialog"));
    btn.remove();
    await expect(rerender({ open: false })).resolves.toBeUndefined();
    expect(document.activeElement).toBe(document.body);
    // The helper directly: release with a detached opener does not throw.
    const b2 = opener();
    const dialog = document.createElement("div");
    dialog.tabIndex = -1;
    document.body.appendChild(dialog);
    const release = openOverlay(dialog, () => {});
    expect(document.activeElement).toBe(dialog);
    b2.remove();
    expect(() => release()).not.toThrow();
    expect(document.activeElement).toBe(document.body);
    expect(() => release()).not.toThrow();
  });

  it("clause 3: repeated open and close leaves no keydown listeners behind", async () => {
    const btn = opener();
    const add = vi.spyOn(document, "addEventListener");
    const remove = vi.spyOn(document, "removeEventListener");
    const onclose = vi.fn();
    const { rerender, unmount } = render(KeymapHelp, { rows: rows(), open: false, onclose });
    for (let i = 0; i < 5; i++) {
      await rerender({ open: true });
      expect(document.activeElement).toBe(screen.getByRole("dialog"));
      await rerender({ open: false });
      expect(document.activeElement).toBe(btn);
    }
    unmount();
    const keydownCalls = (spy: typeof add) => spy.mock.calls.filter(([type]) => type === "keydown");
    expect(keydownCalls(add)).toHaveLength(5);
    expect(keydownCalls(remove)).toHaveLength(5);
    // Every listener added was removed (same function references).
    const added = keydownCalls(add).map(([, fn]) => fn);
    const removed = keydownCalls(remove).map(([, fn]) => fn);
    expect(new Set(removed)).toEqual(new Set(added));
    escape(document.body);
    expect(onclose).not.toHaveBeenCalled();
    add.mockRestore();
    remove.mockRestore();
  });
});


describe("modal dialogs own the keyboard", () => {
  it("no binding fires while an aria-modal dialog is open, and again once it closes", () => {
    const { fired } = mk("other");
    const dlg = document.createElement("div");
    dlg.setAttribute("role", "dialog");
    dlg.setAttribute("aria-modal", "true");
    document.body.append(dlg);
    press(dlg, "j");
    press(document.body, "k");
    expect(fired()).toEqual([]);
    dlg.remove();
    press(document.body, "j");
    expect(fired()).toEqual(["list.next"]);
  });
});
