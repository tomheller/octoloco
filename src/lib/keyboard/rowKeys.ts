// Row keys (U23, U24): row actions and navigation on top of the central keymap.
// ROW_KEYMAP extends KEYMAP, so the help overlay lists these rows too.
// registerRowKeys wires a handler set to a keymap built from ROW_KEYMAP.
import { KEYMAP, createKeymap, type Binding, type Keymap, type KeymapOptions } from "./keymap";

export const WORKSPACE_DIGITS = ["1", "2", "3", "4", "5", "6", "7", "8", "9"] as const;

export const ROW_BINDINGS: readonly Binding[] = [
  { id: "row.done", keys: [{ key: "e" }], description: "Mark done (all selected when any)" },
  { id: "row.snooze", keys: [{ key: "s" }], description: "Snooze" },
  { id: "row.pin", keys: [{ key: "p" }], description: "Pin" },
  { id: "row.open", keys: [{ key: "o" }], description: "Open in browser" },
  { id: "row.wait", keys: [{ key: "w" }], description: "Open in worktree" },
  { id: "row.review", keys: [{ key: "r" }], description: "Review the changes" },
  { id: "row.select", keys: [{ key: "x" }], description: "Toggle selection" },
  { id: "go.waiting", keys: [{ key: "g" }, { key: "w" }], description: "Go to Waiting" },
  { id: "tab.prev", keys: [{ key: "[" }], description: "Previous tab" },
  { id: "tab.next", keys: [{ key: "]" }], description: "Next tab" },
  { id: "disposition.undo", keys: [{ key: "z", mod: true }], description: "Undo last disposition" },
  { id: "help.open", keys: [{ key: "?" }], description: "Keyboard help" },
  ...WORKSPACE_DIGITS.map((d) => ({
    id: `go.workspace.${d}`,
    keys: [{ key: "g" }, { key: d }],
    description: `Go to workspace ${d}`,
  })),
];

export const ROW_KEYMAP: readonly Binding[] = [...KEYMAP, ...ROW_BINDINGS];

export interface RowKeyActions {
  /** Row actions, run on the focused row. */
  done(): void;
  /** Called instead of done() when a selection exists: marks all selected done. */
  doneSelected(): void;
  snooze(): void;
  pin(): void;
  open(): void;
  wait(): void;
  toggleSelect(): void;
  hasSelection(): boolean;
  openWaiting(): void;
  prevTab(): void;
  nextTab(): void;
  undo(): void;
  openHelp(): void;
  /** n is 1 to 9. */
  switchWorkspace(n: number): void;
}

/** Register every row key handler; returns one function that removes them all. */
export function registerRowKeys(km: Keymap, a: RowKeyActions): () => void {
  const offs = [
    km.register("row.done", () => (a.hasSelection() ? a.doneSelected() : a.done())),
    km.register("row.snooze", () => a.snooze()),
    km.register("row.pin", () => a.pin()),
    km.register("row.open", () => a.open()),
    km.register("row.wait", () => a.wait()),
    km.register("row.select", () => a.toggleSelect()),
    km.register("go.waiting", () => a.openWaiting()),
    km.register("tab.prev", () => a.prevTab()),
    km.register("tab.next", () => a.nextTab()),
    km.register("disposition.undo", () => a.undo()),
    km.register("help.open", () => a.openHelp()),
    ...WORKSPACE_DIGITS.map((d) => km.register(`go.workspace.${d}`, () => a.switchWorkspace(Number(d)))),
  ];
  return () => offs.forEach((off) => off());
}

export function createRowKeymap(opts: KeymapOptions = {}): Keymap {
  return createKeymap({ ...opts, table: opts.table ?? ROW_KEYMAP });
}

/**
 * The bindings the app has a destination for today: the central keys plus the
 * U24 navigation keys, plus row.wait (w: open in worktree, G3). The other row
 * action keys (U23) have no destination yet, so they are left out rather
 * than advertised in the help. go.workspace.1-9 (U24) select the n-th workspace.
 */
/** Row keys the inbox handles: done, snooze, pin, open (the Inbox row actions) w (worktree, G3) and r (review view, U58). */
const APP_ROW_IDS = new Set(["row.done", "row.snooze", "row.pin", "row.open", "row.wait", "row.review"]);

export const APP_KEYMAP: readonly Binding[] = ROW_KEYMAP.filter(
  (b) => APP_ROW_IDS.has(b.id) || !b.id.startsWith("row."),
);

/** The inbox tabs `[` and `]` cycle through, in sidebar order. */
export const TAB_ORDER = ["inbox", "Pinned", "Waiting", "Done"] as const;

/** The tab `delta` steps from `current`, wrapping; null when `current` is not a tab. */
export function stepTab<T extends string>(current: string, delta: 1 | -1, order: readonly T[] = TAB_ORDER as unknown as readonly T[]): T | null {
  const i = order.indexOf(current as T);
  if (i < 0) return null;
  return order[(i + delta + order.length) % order.length];
}
