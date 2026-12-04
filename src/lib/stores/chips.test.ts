// U26: `/` opens search with filter chips; active chips are removable pills.
import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createKeymap } from "../keyboard/keymap";
import { createSearchChips, pillsOf, type SearchChips, type SearchState } from "./chips";
import { createQueryStore } from "./query";
import Inbox from "../inbox/Inbox.svelte";
import type { InboxScreenState } from "../inbox/screen";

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
    const { search, store } = setup("repo:acme/api author:tosca fix login");
    const seen: SearchState[] = [];
    search.subscribe((s) => seen.push(s));
    expect(search.remove("repo:acme/api")).toBe(true);
    expect(pillsOf(store).map((p) => p.id)).toEqual(["author:tosca"]);
    expect(store.get().filters.text).toBe("fix login");
    expect(seen[seen.length - 1].pills.map((p) => p.id)).toEqual(["author:tosca"]);
    expect(search.remove("repo:acme/api")).toBe(false);
  });

  it("a chip added to the query shows up as a pill", () => {
    const { search, store } = setup();
    expect(search.get().pills).toEqual([]);
    store.addChip("org", "acme");
    expect(search.get().pills.map((p) => p.id)).toEqual(["org:acme"]);
  });

  it("the Inbox renders each active chip as a removable pill above the list; removing one updates the query", async () => {
    const { search, store } = setup("repo:acme/api author:tosca fix login");
    const st: InboxScreenState = { status: "error", data: null, error: "Database" };
    render(Inbox, { inbox: st, now: 0, viewportHeight: 600, search, queryStore: store });
    const pills = screen.getAllByTestId("filter-pill");
    expect(pills.map((p) => p.dataset.id)).toEqual(["repo:acme/api", "author:tosca"]);
    const heading = screen.getByRole("heading", { name: "Inbox" });
    const banner = screen.getByTestId("inbox-error");
    expect(heading.compareDocumentPosition(pills[0]) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(pills[0].compareDocumentPosition(banner) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Remove filter repo: acme/api" }));
    expect(screen.getAllByTestId("filter-pill").map((p) => p.dataset.id)).toEqual(["author:tosca"]);
    expect(store.get().text).toBe("author:tosca fix login");
  });

  it("/ opens a search box in the Inbox", async () => {
    const { search, store } = setup();
    const st: InboxScreenState = { status: "error", data: null, error: "Database" };
    render(Inbox, { inbox: st, now: 0, viewportHeight: 600, search, queryStore: store });
    expect(screen.queryByTestId("search-input")).toBeNull();
    press("/");
    expect(await screen.findByTestId("search-input")).toBeTruthy();
  });
});
