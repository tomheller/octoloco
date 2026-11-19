// Focus and Escape handling for a modal overlay (U5 help overlay). Kept out of
// the component so the overlay stays presentation.
//
// openOverlay(dialog, onEscape):
// - remembers the element focused before opening (the opener),
// - moves focus into the dialog (the dialog itself; give it tabindex="-1"),
// - listens for Escape on the dialog's document and calls onEscape,
// - returns release(), which removes that one listener and puts focus back on
//   the opener. If the opener has left the DOM (or there was none), focus is
//   not forced anywhere: whatever was focused inside the dialog is blurred so
//   focus falls back to the body. release() never throws and is idempotent.

export function openOverlay(dialog: HTMLElement, onEscape: () => void): () => void {
  const doc = dialog.ownerDocument;
  const active = doc.activeElement;
  const opener = active instanceof HTMLElement && active !== doc.body && !dialog.contains(active) ? active : null;

  if (!dialog.contains(doc.activeElement)) dialog.focus();

  const onKeydown = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || e.defaultPrevented || e.isComposing) return;
    e.preventDefault();
    onEscape();
  };
  doc.addEventListener("keydown", onKeydown);

  let released = false;
  return () => {
    if (released) return;
    released = true;
    doc.removeEventListener("keydown", onKeydown);
    if (opener && opener.isConnected) {
      opener.focus();
      return;
    }
    const now = doc.activeElement;
    if (now instanceof HTMLElement && dialog.contains(now)) now.blur();
  };
}
