// U26: `/` opens search with filter chips; active chips are removable pills.
import { afterEach, describe, expect, it, vi } from "vitest";
import { createKeymap } from "../keyboard/keymap";
import { createSearchChips, pillsOf, type SearchChips, type SearchState } from "./chips";
import { createQueryStore } from "./query";

let cleanup: (() => void) | null = null;
afterEach(() => cleanup?.());

function setup(text = "") {
  const store = createQueryStore(text);
  const search = createSearchChips(store);
  const km = createKeymap({ platform: "other" });
  const detach = km.attach(document);
  const onOpen = vi.fn();
  search.registerKey(km, onOpen);
  cleanup = () => { detach(); km.dispose(); search.dispose(); };
  return { store, search, onOpen };
}

const press = (key: string, target: EventTarget = document) =>
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));

describe("U26: search and chips", () => {
  it("/ opens search", () => {
    const { search, onOpen } = setup();
    expect(search.get().open).toBe(false);
    press("/");
    expect(search.get().open).toBe(true);
    expect(onOpen).toHaveBeenCalledTimes(1);
  });

  it("/ typed into an input does not open search", () => {
    const { search } = setup();
    const input = document.createElement("input");
    document.body.appendChild(input);
    press("/", input);
    input.remove();
    expect(search.get().open).toBe(false);
  });

  it("each active chip renders a removable pill", () => {
    const { search } = setup('repo:acme/api label:"needs review" reason:ci-failing age:>3d is:stale fix login');
    const pills = search.get().pills;
    expect(pills.map((p) => p.label)).toEqual([
      "repo: acme/api",
      "label: needs review",
      "reason: ci failing",
      "age >3d",
      "stale only",
    ]);
    expect(pills.every((p) => p.removeLabel.startsWith("Remove filter "))).toBe(true);
  });

  it("removing a pill removes only that chip and notifies subscribers", () => {
    const { search, store } = setup("repo:acme/api author:tomh fix login");
    const seen: SearchState[] = [];
    search.subscribe((s) => seen.push(s));
    expect(search.remove("repo:acme/api")).toBe(true);
    expect(pillsOf(store).map((p) => p.id)).toEqual(["author:tomh"]);
    expect(store.get().filters.text).toBe("fix login");
    expect(seen[seen.length - 1].pills.map((p) => p.id)).toEqual(["author:tomh"]);
    expect(search.remove("repo:acme/api")).toBe(false);
  });

  it("a chip added to the query shows up as a pill", () => {
    const { search, store } = setup();
    expect(search.get().pills).toEqual([]);
    store.addChip("org", "acme");
    expect(search.get().pills.map((p) => p.id)).toEqual(["org:acme"]);
  });
});
