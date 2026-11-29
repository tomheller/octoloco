// U27: saved filters. The active chip set is saved under a name and re-applied.
// The sidebar list is a separate item (#183, #193). Persistence to the saved_filter table goes
// through a port the app supplies; this module only names, stores and applies
// the query JSON that query.ts already serializes.

import { chips, createQueryStore, type QueryStore } from "./query";

export interface SavedFilterRow {
  name: string;
  json: string;
}

/** Where saved filters live (the saved_filter table, through the app's commands). */
export interface SavedFilterPort {
  list(): Promise<SavedFilterRow[]>;
  save(row: SavedFilterRow): Promise<void>;
  remove(name: string): Promise<void>;
}

const MAX_NAME = 100;

/** The name as stored: trimmed, at most 100 characters; "" when unusable. */
export function cleanName(name: unknown): string {
  if (typeof name !== "string") return "";
  return name.trim().slice(0, MAX_NAME);
}

/** Saves the query's current chips under `name`; false when the name is unusable. */
export async function saveFilter(port: SavedFilterPort, query: QueryStore, name: unknown): Promise<boolean> {
  const n = cleanName(name);
  if (n === "") return false;
  await port.save({ name: n, json: query.toJSON(n) });
  return true;
}

/** Re-applies the saved filter called `name` to `query`; false when there is none. */
export async function applySavedFilter(port: SavedFilterPort, query: QueryStore, name: unknown): Promise<boolean> {
  const n = cleanName(name);
  const row = (await port.list()).find((r) => r.name === n);
  return row ? query.loadJSON(row.json) : false;
}

/** The chip labels a saved filter would show, for the sidebar list; [] when unknown. */
export async function savedFilterChips(port: SavedFilterPort, name: unknown): Promise<string[]> {
  const n = cleanName(name);
  const row = (await port.list()).find((r) => r.name === n);
  if (!row) return [];
  const probe = createQueryStore();
  if (!probe.loadJSON(row.json)) return [];
  return chips(probe.get().filters).map((c) => c.label);
}

/** Deletes the saved filter called `name`; false when the name is unusable. */
export async function deleteFilter(port: SavedFilterPort, name: unknown): Promise<boolean> {
  const n = cleanName(name);
  if (n === "") return false;
  await port.remove(n);
  return true;
}
