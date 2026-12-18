// Central keymap (U5). One table, KEYMAP, is the single source of truth: the
// same entries drive dispatch (createKeymap) and the help overlay (helpRows),
// so adding a binding here adds a help row. Pure TS, no Svelte.
//
// Rules:
// - A plain-key binding fires only with no Ctrl, Alt or Meta held. Shift also
//   blocks letters and named keys (Shift+j, Shift+Enter do not fire j, Enter);
//   for punctuation such as "/" Shift is ignored, since some layouts need it
//   to type the character at all and event.key already names the character.
// - "mod" is Cmd (metaKey) on macOS and Ctrl elsewhere; the other modifier
//   blocks it. The platform comes from detectPlatform(), which tests inject.
// - A sequence ("g" then "i") waits sequenceTimeoutMs for its second key; the
//   timeout resets the pending "g". A different second key cancels the
//   sequence and is then handled as a normal key.
// - Keys typed into input, textarea, select, contenteditable or role=textbox
//   elements (or anything inside one), key repeats and IME composition are
//   ignored. targetKind() is the one pure decision about the event target.
// - While a modal dialog (aria-modal="true") is in the document, no binding fires.
// - Enter on a focused button, link or summary (native or ARIA role=button /
//   role=link, or anything inside one) is left to the browser: the keymap does
//   not call the Enter handler and does not preventDefault, so the element
//   activates as usual. Only Enter is passed through: j, k, "/" and the other
//   bindings still fire with a button or link focused, since those keys do
//   nothing native there. Space is not bound, so it is never intercepted.
// - Duplicates are refused with a typed KeymapError: two table entries with
//   the same keys (DUPLICATE_BINDING), or a second handler for a binding id
//   that already has a live one (DUPLICATE_HANDLER). Registering an id that is
//   not in the table is UNKNOWN_BINDING.

export type Platform = "mac" | "other";

/** One keystroke. `key` is KeyboardEvent.key (letters lower case). */
export interface Chord {
  key: string;
  mod?: boolean;
}

export interface Binding {
  id: string;
  /** One chord, or several pressed in order (a sequence). */
  keys: readonly Chord[];
  description: string;
}

export const KEYMAP: readonly Binding[] = [
  { id: "list.next", keys: [{ key: "j" }], description: "Next item" },
  { id: "list.prev", keys: [{ key: "k" }], description: "Previous item" },
  { id: "list.open", keys: [{ key: "Enter" }], description: "Open item" },
  { id: "search.focus", keys: [{ key: "/" }], description: "Search" },
  { id: "go.inbox", keys: [{ key: "g" }, { key: "i" }], description: "Go to inbox" },
  { id: "palette.open", keys: [{ key: "k", mod: true }], description: "Command palette" },
];

export const SEQUENCE_TIMEOUT_MS = 1000;

export type KeymapErrorCode = "DUPLICATE_BINDING" | "DUPLICATE_HANDLER" | "UNKNOWN_BINDING";

export class KeymapError extends Error {
  readonly code: KeymapErrorCode;
  constructor(code: KeymapErrorCode, message: string) {
    super(message);
    this.name = "KeymapError";
    this.code = code;
  }
}

/** The one place the platform is decided; pass a navigator-like to test. */
export function detectPlatform(
  nav: { platform?: string; userAgent?: string } | undefined = typeof navigator === "undefined" ? undefined : navigator,
): Platform {
  const s = `${nav?.platform ?? ""} ${nav?.userAgent ?? ""}`;
  return /Mac|iPhone|iPad|iPod/i.test(s) ? "mac" : "other";
}

export interface HelpRow {
  id: string;
  /** One label per keystroke, e.g. ["g", "i"] or ["⌘K"]. */
  keys: string[];
  description: string;
}

const KEY_LABEL: Record<string, string> = { Enter: "↵" };

function chordLabel(c: Chord, platform: Platform): string {
  const base = KEY_LABEL[c.key] ?? c.key;
  if (!c.mod) return base;
  return platform === "mac" ? `⌘${base.toUpperCase()}` : `Ctrl+${base.toUpperCase()}`;
}

/** The help overlay's rows, derived from the table and nothing else. */
export function helpRows(table: readonly Binding[], platform: Platform): HelpRow[] {
  return table.map((b) => ({
    id: b.id,
    keys: b.keys.map((c) => chordLabel(c, platform)),
    description: b.description,
  }));
}

const chordId = (c: Chord) => `${c.mod ? "mod+" : ""}${c.key}`;
const sequenceId = (keys: readonly Chord[]) => keys.map(chordId).join(" ");

/**
 * What a keydown target is, for the keymap:
 * - "text-entry": typing goes into it (input, textarea, select, contenteditable,
 *   role=textbox, or inside one); the keymap ignores every key there.
 * - "activatable": a button, link or summary (native or ARIA role, or inside
 *   one); Enter is left to the browser there, other keys dispatch as usual.
 * - "other": everything else, including non-elements and null.
 * Pure: it reads only the element and its ancestors.
 */
export type TargetKind = "text-entry" | "activatable" | "other";

const TEXT_ENTRY = 'input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]';
const ACTIVATABLE = 'button, a[href], summary, [role="button"], [role="link"]';

export function targetKind(target: EventTarget | null): TargetKind {
  if (!target || typeof (target as Element).closest !== "function") return "other";
  const el = target as Element;
  if ((el as HTMLElement).isContentEditable || el.closest(TEXT_ENTRY) !== null) return "text-entry";
  if (el.closest(ACTIVATABLE) !== null) return "activatable";
  return "other";
}

const isLetter = (k: string) => k.length === 1 && k.toLowerCase() !== k.toUpperCase();

/** Does this event press exactly `c` on `platform`? */
export function matchesChord(e: KeyboardEvent, c: Chord, platform: Platform): boolean {
  if (e.key.toLowerCase() !== c.key.toLowerCase()) return false;
  if (e.altKey) return false;
  if (c.mod) {
    const want = platform === "mac" ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
    return want && !e.shiftKey;
  }
  if (e.ctrlKey || e.metaKey) return false;
  const shiftMatters = isLetter(c.key) || c.key.length > 1;
  // Caps lock gives "J" without shiftKey and still counts; Shift+j never does.
  return !(shiftMatters && e.shiftKey);
}

export type Handler = (e: KeyboardEvent) => void;

export interface KeymapOptions {
  table?: readonly Binding[];
  platform?: Platform;
  sequenceTimeoutMs?: number;
}

export interface Keymap {
  readonly platform: Platform;
  readonly table: readonly Binding[];
  /** Register the handler for a table binding id; returns its unregister. */
  register(id: string, handler: Handler): () => void;
  /** Dispatch one keydown; true when a registered handler ran. */
  handleKeydown(e: KeyboardEvent): boolean;
  /** Listen for keydown on `target`; returns the detach function. */
  attach(target: EventTarget): () => void;
  /** Help overlay rows for this keymap's table and platform. */
  helpRows(): HelpRow[];
  /** True while the first key of a sequence waits for its second. */
  readonly pending: boolean;
  dispose(): void;
}

export function createKeymap(opts: KeymapOptions = {}): Keymap {
  const table = opts.table ?? KEYMAP;
  const platform = opts.platform ?? detectPlatform();
  const timeoutMs = opts.sequenceTimeoutMs ?? SEQUENCE_TIMEOUT_MS;

  const seen = new Map<string, string>();
  const ids = new Set<string>();
  for (const b of table) {
    const sid = sequenceId(b.keys);
    const other = seen.get(sid);
    if (other !== undefined || ids.has(b.id)) {
      throw new KeymapError("DUPLICATE_BINDING", `binding ${b.id} duplicates ${other ?? b.id} (${sid})`);
    }
    seen.set(sid, b.id);
    ids.add(b.id);
  }

  const handlers = new Map<string, { handler: Handler }>();
  let pendingFirst: Chord | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function clearPending() {
    pendingFirst = null;
    if (timer !== null) clearTimeout(timer);
    timer = null;
  }

  function fire(b: Binding, e: KeyboardEvent): boolean {
    const h = handlers.get(b.id);
    if (!h) return false;
    e.preventDefault();
    h.handler(e);
    return true;
  }

  function handleKeydown(e: KeyboardEvent): boolean {
    if (e.repeat || e.isComposing || e.keyCode === 229) return false;
    // A modal dialog owns the keyboard: j, e, s, w and the rest must not act on
    // the list behind it.
    const doc = (e.target as Node | null)?.ownerDocument ?? (typeof document === "undefined" ? null : document);
    if (doc?.querySelector('[aria-modal="true"]')) {
      clearPending();
      return false;
    }
    const kind = targetKind(e.target);
    if (kind === "text-entry" || (kind === "activatable" && e.key === "Enter")) {
      clearPending();
      return false;
    }

    if (pendingFirst) {
      const first = pendingFirst;
      clearPending();
      const seq = table.find(
        (b) => b.keys.length === 2 && sequenceId([b.keys[0]]) === chordId(first) && matchesChord(e, b.keys[1], platform),
      );
      if (seq) return fire(seq, e);
      // A different second key: the sequence is cancelled; handle it normally.
    }

    const single = table.find((b) => b.keys.length === 1 && matchesChord(e, b.keys[0], platform));
    if (single) return fire(single, e);

    const starts = table.find((b) => b.keys.length === 2 && matchesChord(e, b.keys[0], platform));
    if (starts) {
      pendingFirst = starts.keys[0];
      timer = setTimeout(clearPending, timeoutMs);
    }
    return false;
  }

  return {
    platform,
    table,
    register(id, handler) {
      if (!ids.has(id)) throw new KeymapError("UNKNOWN_BINDING", `no binding ${id} in the keymap table`);
      if (handlers.has(id)) throw new KeymapError("DUPLICATE_HANDLER", `binding ${id} already has a handler`);
      const entry = { handler };
      handlers.set(id, entry);
      return () => {
        // Only remove this registration, never a later one for the same id.
        if (handlers.get(id) === entry) handlers.delete(id);
      };
    },
    handleKeydown,
    attach(target) {
      const listener = (e: Event) => handleKeydown(e as KeyboardEvent);
      target.addEventListener("keydown", listener);
      return () => target.removeEventListener("keydown", listener);
    },
    helpRows: () => helpRows(table, platform),
    get pending() {
      return pendingFirst !== null;
    },
    dispose() {
      clearPending();
      handlers.clear();
    },
  };
}
