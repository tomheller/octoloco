import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import SnoozePopover from "./SnoozePopover.svelte";
import { customUntil, lastSnooze, snoozeOptions, snoozeUntil } from "./snooze";

// Wed 2026-12-16 14:30 local
const NOW = new Date(2026, 11, 16, 14, 30, 0).getTime();

describe("snooze presets", () => {
  it("1h and 4h add hours; tomorrow is 09:00 local the next day; next week is the coming Monday 09:00", () => {
    expect(snoozeUntil("1h", NOW)).toBe(new Date(NOW + 3600_000).toISOString().replace(/\.\d{3}Z$/, "Z"));
    expect(snoozeUntil("4h", NOW)).toBe(new Date(NOW + 4 * 3600_000).toISOString().replace(/\.\d{3}Z$/, "Z"));
    expect(new Date(snoozeUntil("tomorrow", NOW)!).getTime()).toBe(new Date(2026, 11, 17, 9, 0).getTime());
    expect(new Date(snoozeUntil("week", NOW)!).getTime()).toBe(new Date(2026, 11, 21, 9, 0).getTime());
    expect(snoozeUntil("custom", NOW)).toBeNull();
  });
  it("next week is never today, even on a Monday", () => {
    const mon = new Date(2026, 11, 14, 8, 0).getTime();
    expect(new Date(snoozeUntil("week", mon)!).getTime()).toBe(new Date(2026, 11, 21, 9, 0).getTime());
  });
  it("lists five options keyed 1 to 5", () => {
    expect(snoozeOptions(NOW).map((o) => o.key)).toEqual(["1", "2", "3", "4", "5"]);
  });
  it("custom must parse and lie in the future", () => {
    expect(customUntil("2026-12-20T10:00", NOW)).not.toBeNull();
    expect(customUntil("2026-12-01T10:00", NOW)).toBeNull();
    expect(customUntil("", NOW)).toBeNull();
  });
  it("the remembered preset falls back to tomorrow", () => {
    expect(lastSnooze({ getItem: () => "4h" })).toBe("4h");
    expect(lastSnooze({ getItem: () => "bogus" })).toBe("tomorrow");
    expect(lastSnooze(null)).toBe("tomorrow");
  });
});

describe("SnoozePopover", () => {
  const anchor = () => {
    const a = document.createElement("button");
    document.body.append(a);
    return a;
  };
  it("a number key picks that preset", async () => {
    const onpick = vi.fn();
    render(SnoozePopover, { props: { anchor: anchor(), now: NOW, onpick, onclose: () => {} } });
    await fireEvent.keyDown(window, { key: "2" });
    expect(onpick).toHaveBeenCalledWith(snoozeUntil("4h", NOW), "4h");
  });
  it("Enter repeats the last used", async () => {
    const onpick = vi.fn();
    render(SnoozePopover, { props: { anchor: anchor(), now: NOW, last: "week", onpick, onclose: () => {} } });
    await fireEvent.keyDown(window, { key: "Enter" });
    expect(onpick).toHaveBeenCalledWith(snoozeUntil("week", NOW), "week");
  });
  it("Enter on a focused option is left to that option, not repeated as the last", async () => {
    const onpick = vi.fn();
    const { container } = render(SnoozePopover, { props: { anchor: anchor(), now: NOW, last: "week", onpick, onclose: () => {} } });
    const custom = document.body.querySelector('[data-snooze="custom"]') as HTMLElement;
    expect(custom).toBeTruthy();
    await fireEvent.keyDown(custom, { key: "Enter" });
    expect(onpick).not.toHaveBeenCalled();
    expect(container).toBeTruthy();
  });
  it("Custom reveals a date field and snoozes only to a future time", async () => {
    const onpick = vi.fn();
    render(SnoozePopover, { props: { anchor: anchor(), now: NOW, onpick, onclose: () => {} } });
    await fireEvent.click(screen.getByText("Custom…"));
    const go = screen.getByRole("button", { name: "Snooze" });
    expect((go as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.input(screen.getByLabelText("Snooze until"), { target: { value: "2026-12-20T10:00" } });
    expect((go as HTMLButtonElement).disabled).toBe(false);
    await fireEvent.click(go);
    expect(onpick).toHaveBeenCalledTimes(1);
  });
});
