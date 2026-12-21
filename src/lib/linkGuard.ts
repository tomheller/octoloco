// A link never navigates the app window (there is no address bar and no way
// back). A primary click on an anchor is caught where the anchor handles it,
// but a middle click fires `auxclick` rather than `click`, and a modified
// click or a stray anchor in rendered text would otherwise follow its href
// inside the app. This guard catches all of them at the document, after the
// anchor's own handler has had its say (so a link that opens itself is not
// opened twice): web links go
// to the default browser, in-page `#` links keep working on a primary click
// only, and every other target (file:, javascript:, mailto:...) is dropped.
// The Rust side refuses any navigation off the app's own pages as well
// (src-tauri/src/nav_guard.rs); this is the friendly half.
import { isWebUrl, openExternal, type OpenUrl } from "./opener";

function anchorOf(target: EventTarget | null): HTMLAnchorElement | null {
  const el = target instanceof Element ? target : null;
  return el ? el.closest("a[href]") : null;
}

/** Installs the guard on `doc`; returns a function that removes it. */
export function installLinkGuard(doc: Document = document, open: OpenUrl = openExternal): () => void {
  const handle = (e: Event) => {
    const a = anchorOf(e.target);
    if (!a) return;
    const href = a.getAttribute("href") ?? "";
    const primary = e.type === "click" && (e as MouseEvent).button === 0;
    // A plain click on an in-page link is the app's own routing.
    if (href.startsWith("#") && primary) return;
    // A handler that already took over (preventDefault) needs nothing more.
    if (e.defaultPrevented) return;
    e.preventDefault();
    if (isWebUrl(href)) void open(href);
  };
  doc.addEventListener("click", handle);
  doc.addEventListener("auxclick", handle);
  return () => {
    doc.removeEventListener("click", handle);
    doc.removeEventListener("auxclick", handle);
  };
}
