import { fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { describe, expect, it, vi } from "vitest";
import Avatar from "./Avatar.svelte";
import Kbd from "./Kbd.svelte";
import Popover from "./Popover.svelte";
import StatusGlyph from "./StatusGlyph.svelte";
import { actorFromLogin, initialsOf, isBotLogin, tintOf } from "./avatar";

describe("avatar helpers", () => {
  it("detects bots by suffix and never marks a human a bot", () => {
    expect(isBotLogin("dependabot[bot]")).toBe(true);
    expect(isBotLogin("renovate-bot")).toBe(true);
    expect(isBotLogin("carol")).toBe(false);
    expect(actorFromLogin("carol").kind).toBe("user");
    expect(actorFromLogin("dependabot[bot]").kind).toBe("bot");
  });
  it("derives initials and a stable tint 1..6", () => {
    expect(initialsOf("Priya Raman")).toBe("PR");
    expect(initialsOf("carol")).toBe("CA");
    expect(initialsOf("dependabot[bot]")).toBe("DE");
    expect(tintOf("carol")).toBe(tintOf("carol"));
    for (const l of ["a", "bb", "carol", "x-y"]) expect(tintOf(l)).toBeGreaterThanOrEqual(1);
  });
});

describe("Avatar", () => {
  it("renders three distinct shapes", () => {
    const u = render(Avatar, { actor: { kind: "user", login: "carol" } });
    expect(u.container.querySelector("[data-kind=user]")?.textContent).toBe("CA");
    const t = render(Avatar, { actor: { kind: "team", login: "platform" } });
    expect(t.container.querySelector("[data-kind=team] svg")).not.toBeNull();
    const b = render(Avatar, { actor: { kind: "bot", login: "dependabot[bot]" } });
    expect(b.container.querySelector("[data-kind=bot] svg")).not.toBeNull();
  });
});

describe("Kbd and StatusGlyph", () => {
  it("Kbd shows its keys", () => {
    render(Kbd, { keys: "⌘K" });
    expect(screen.getByText("⌘K").tagName).toBe("KBD");
  });
  it("StatusGlyph pairs every state with a shape and a text label", () => {
    const { container } = render(StatusGlyph, { kind: "ci", state: "FAILURE" });
    expect(container.querySelector("svg")).not.toBeNull();
    expect(screen.getByText("CI failing")).toBeTruthy();
    const pr = render(StatusGlyph, { kind: "pr", state: "MERGED", label: true });
    expect(pr.container.querySelector("[data-state=merged]")).not.toBeNull();
  });
});

describe("Popover", () => {
  it("closes on Escape and on an outside press, not on an inside press", async () => {
    const onclose = vi.fn();
    const anchor = document.createElement("button");
    document.body.append(anchor);
    const children = createRawSnippet(() => ({ render: () => "<button>inside</button>" }));
    render(Popover, { props: { anchor, label: "Snooze", onclose, children } });
    await fireEvent.pointerDown(screen.getByText("inside"));
    expect(onclose).not.toHaveBeenCalled();
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(onclose).toHaveBeenCalledTimes(1);
    await fireEvent.pointerDown(document.body);
    expect(onclose).toHaveBeenCalledTimes(2);
    expect(screen.getByRole("dialog", { name: "Snooze" })).toBeTruthy();
  });
});
