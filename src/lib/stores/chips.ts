// Search with removable filter chips (U26). `/` opens search; every active chip
// of the query store becomes a pill above the inbox list, and removing a pill
// removes that chip from the query. Pure TS over the query store and keymap;
// a view only reads `pills` and calls `remove`.

import type { Keymap } from "../keyboard/keymap";
import { chips, type Chip, type ChipKey, type QueryStore } from "./query";

export interface Pill {
  /** Stable id: "key:value". */
  id: string;
  key: ChipKey;
  value: string;
  label: string;
  /** Accessible name of the pill's remove button. */
  removeLabel: string;
}

export function toPill(c: Chip): Pill {
  return { id: `${c.key}:${c.value}`, key: c.key, value: c.value, label: c.label, removeLabel: `Remove filter ${c.label}` };
}

/** The pills for a query store's current filters, in chip order. */
export function pillsOf(store: QueryStore): Pill[] {
  return chips(store.get().filters).map(toPill);
}

export interface SearchState {
  open: boolean;
  /** The search box text. */
  text: string;
  pills: Pill[];
}

export interface SearchChips {
  /** Svelte store contract: called now and after every change. */
  subscribe(run: (s: SearchState) => void): () => void;
  get(): SearchState;
  open(): void;
  close(): void;
  /** Removes the pill's chip from the query; false when no such pill is active. */
  remove(id: string): boolean;
  /** Registers `/` (search.focus) on the keymap, calling `onOpen` after opening; returns unregister. */
  registerKey(km: Keymap, onOpen?: () => void): () => void;
  dispose(): void;
}

export function createSearchChips(store: QueryStore): SearchChips {
  let isOpen = false;
  const subs = new Set<(s: SearchState) => void>();
  const snapshot = (): SearchState => ({ open: isOpen, text: store.get().text, pills: pillsOf(store) });
  const emit = () => {
    const s = snapshot();
    for (const run of [...subs]) {
      try {
        run(s);
      } catch {
        // a broken subscriber never stops the others
      }
    }
  };
  const unsubscribe = store.subscribe(() => {
    if (subs.size) emit();
  });

  const setOpen = (v: boolean) => {
    if (isOpen === v) return;
    isOpen = v;
    emit();
  };

  return {
    subscribe(run) {
      subs.add(run);
      try {
        run(snapshot());
      } catch {
        // ignore
      }
      return () => {
        subs.delete(run);
      };
    },
    get: snapshot,
    open: () => setOpen(true),
    close: () => setOpen(false),
    remove(id) {
      const pill = pillsOf(store).find((p) => p.id === id);
      if (!pill) return false;
      store.removeChip(pill.key, pill.value);
      return true;
    },
    registerKey(km, onOpen = () => {}) {
      return km.register("search.focus", () => {
        setOpen(true);
        onOpen();
      });
    },
    dispose() {
      unsubscribe();
      subs.clear();
    },
  };
}
