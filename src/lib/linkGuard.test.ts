import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";
import type { OpenUrl } from "./opener";
import { installLinkGuard } from "./linkGuard";

let off: () => void;
let open: Mock<OpenUrl>;

beforeEach(() => {
  document.body.innerHTML = "";
  open = vi.fn<OpenUrl>(async () => true);
  off = installLinkGuard(document, open);
});
afterEach(() => off());

function anchor(href: string, inner = "link"): HTMLAnchorElement {
  const a = document.createElement("a");
  a.setAttribute("href", href);
  a.innerHTML = inner;
  document.body.append(a);
  return a;
}

/** Fires the event and says whether the browser would still have followed the link. */
function fire(el: Element, type: "click" | "auxclick", init: MouseEventInit = {}): boolean {
  const e = new MouseEvent(type, { bubbles: true, cancelable: true, ...init });
  el.dispatchEvent(e);
  return !e.defaultPrevented;
}

describe("a link never navigates the app window", () => {
  it("a middle click on a web link opens the browser instead of navigating", () => {
    const a = anchor("https://github.com/acme/web/pull/412");
    expect(fire(a, "auxclick", { button: 1 })).toBe(false);
    expect(open).toHaveBeenCalledWith("https://github.com/acme/web/pull/412");
  });

  it("a plain click on a web link opens the browser instead of navigating", () => {
    const a = anchor("https://example.com/x");
    expect(fire(a, "click", { button: 0 })).toBe(false);
    expect(open).toHaveBeenCalledWith("https://example.com/x");
  });

  it("a click with a modifier key (new tab, new window) does not navigate either", () => {
    const a = anchor("https://example.com/x");
    for (const mod of [{ ctrlKey: true }, { metaKey: true }, { shiftKey: true }, { altKey: true }]) {
      expect(fire(a, "click", { button: 0, ...mod })).toBe(false);
    }
    expect(open).toHaveBeenCalledTimes(4);
  });

  it("a click on something inside the link counts as a click on the link", () => {
    const a = anchor("https://example.com/x", "<span><b>deep</b></span>");
    expect(fire(a.querySelector("b")!, "auxclick", { button: 1 })).toBe(false);
    expect(open).toHaveBeenCalledOnce();
  });

  it("a right-button auxclick is stopped as well", () => {
    expect(fire(anchor("https://example.com/x"), "auxclick", { button: 2 })).toBe(false);
  });

  it("other schemes are dropped without opening anything", () => {
    for (const href of ["javascript:alert(1)", "file:///etc/passwd", "mailto:a@b.c", "data:text/html,hi", "//evil.example/x", "relative/page.html"]) {
      const a = anchor(href);
      expect(fire(a, "click", { button: 0 }), href).toBe(false);
      expect(fire(a, "auxclick", { button: 1 }), href).toBe(false);
    }
    expect(open).not.toHaveBeenCalled();
  });

  it("a plain click on an in-page link still works", () => {
    expect(fire(anchor("#/"), "click", { button: 0 })).toBe(true);
    expect(fire(anchor("#inbox"), "click", { button: 0 })).toBe(true);
    expect(open).not.toHaveBeenCalled();
  });

  it("a middle click on an in-page link does not open a window", () => {
    expect(fire(anchor("#/"), "auxclick", { button: 1 })).toBe(false);
    expect(open).not.toHaveBeenCalled();
  });

  it("leaves a link alone once its own handler has taken over, so it opens once", () => {
    const a = anchor("https://example.com/x");
    const own = vi.fn((e: Event) => {
      e.preventDefault();
      void open("https://example.com/x");
    });
    a.addEventListener("click", own);
    expect(fire(a, "click", { button: 0 })).toBe(false);
    expect(own).toHaveBeenCalledOnce();
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("ignores clicks that are not on a link", () => {
    const p = document.createElement("p");
    document.body.append(p);
    expect(fire(p, "click", { button: 0 })).toBe(true);
    expect(fire(p, "auxclick", { button: 1 })).toBe(true);
    expect(open).not.toHaveBeenCalled();
  });

  it("stops guarding once removed", () => {
    off();
    expect(fire(anchor("https://example.com/x"), "auxclick", { button: 1 })).toBe(true);
    expect(open).not.toHaveBeenCalled();
  });
});
