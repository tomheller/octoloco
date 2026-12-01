// U27: a saved chip set is stored by name, and re-applying it restores its chips.
import { describe, expect, it } from "vitest";
import { createQueryStore, chips } from "./query";
import { applySavedFilter, deleteFilter, saveFilter, savedFilterChips, type SavedFilterPort, type SavedFilterRow } from "./savedFilters";

function memoryPort(): SavedFilterPort & { rows: Map<string, string> } {
  const rows = new Map<string, string>();
  return {
    rows,
    async list(): Promise<SavedFilterRow[]> {
      return [...rows].map(([name, json]) => ({ name, json }));
    },
    async save(row) {
      rows.set(row.name, row.json);
    },
    async remove(name) {
      rows.delete(name);
    },
  };
}

describe("U27: saved filters", () => {
  it("a saved chip set is stored under its name with its chips", async () => {
    const port = memoryPort();
    const query = createQueryStore('repo:acme/api label:"needs review" is:stale');
    expect(await saveFilter(port, query, "  Stale api  ")).toBe(true);

    expect([...port.rows.keys()]).toEqual(["Stale api"]);
    const saved = JSON.parse(port.rows.get("Stale api")!);
    expect(saved.name).toBe("Stale api");
    expect(saved.filters.repo).toEqual(["acme/api"]);
    expect(saved.filters.label).toEqual(["needs review"]);
    expect(saved.filters.stale).toBe(true);
    expect(await savedFilterChips(port, "Stale api")).toEqual(chips(query.get().filters).map((c) => c.label));
  });

  it("refuses a blank name without saving", async () => {
    const port = memoryPort();
    expect(await saveFilter(port, createQueryStore("org:acme"), "   ")).toBe(false);
    expect(port.rows.size).toBe(0);
  });

  it("re-applying a saved set restores its chips", async () => {
    const port = memoryPort();
    const original = createQueryStore("org:acme reason:ci-failing age:>3d");
    await saveFilter(port, original, "Red CI");

    const fresh = createQueryStore();
    expect(chips(fresh.get().filters)).toEqual([]);
    expect(await applySavedFilter(port, fresh, "Red CI")).toBe(true);
    expect(chips(fresh.get().filters)).toEqual(chips(original.get().filters));
  });

  it("applying an unknown name changes nothing", async () => {
    const port = memoryPort();
    const query = createQueryStore("org:acme");
    expect(await applySavedFilter(port, query, "missing")).toBe(false);
    expect(chips(query.get().filters).map((c) => c.label)).toEqual(["org: acme"]);
  });

  it("deleting removes the saved set", async () => {
    const port = memoryPort();
    await saveFilter(port, createQueryStore("org:acme"), "Acme");
    expect(await deleteFilter(port, "Acme")).toBe(true);
    expect(port.rows.size).toBe(0);
  });
});
