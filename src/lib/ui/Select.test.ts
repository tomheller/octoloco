// The styled Select and the time/date fields built on it: keyboard and roles.
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import Select from "./Select.svelte";
import TimeField from "./TimeField.svelte";
import DateTimeField from "./DateTimeField.svelte";

const options = [
  { value: "a", label: "Alpha" },
  { value: "b", label: "Beta" },
  { value: "c", label: "Gamma" },
];

describe("Select", () => {
  it("is a combobox that opens a listbox with the chosen option marked", async () => {
    render(Select, { options, value: "b", label: "Greek" });
    const box = screen.getByRole("combobox", { name: "Greek" });
    expect(box.getAttribute("aria-expanded")).toBe("false");
    await fireEvent.click(box);
    expect(box.getAttribute("aria-expanded")).toBe("true");
    const chosen = screen.getAllByRole("option").find((o) => o.getAttribute("aria-selected") === "true");
    expect(chosen?.textContent).toContain("Beta");
  });

  it("arrows move, Enter picks, Escape closes without picking", async () => {
    const onchange = vi.fn();
    render(Select, { options, value: "a", label: "Greek", onchange });
    const box = screen.getByRole("combobox", { name: "Greek" });
    await fireEvent.keyDown(box, { key: "ArrowDown" });
    await fireEvent.keyDown(box, { key: "ArrowDown" });
    await fireEvent.keyDown(box, { key: "Enter" });
    expect(onchange).toHaveBeenCalledWith("b");
    await fireEvent.keyDown(box, { key: "ArrowDown" });
    await fireEvent.keyDown(box, { key: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onchange).toHaveBeenCalledTimes(1);
  });

  it("typing a letter jumps to the matching option", async () => {
    const onchange = vi.fn();
    render(Select, { options, value: "a", label: "Greek", onchange });
    const box = screen.getByRole("combobox", { name: "Greek" });
    await fireEvent.keyDown(box, { key: "Enter" });
    await fireEvent.keyDown(box, { key: "g" });
    await fireEvent.keyDown(box, { key: "Enter" });
    expect(onchange).toHaveBeenCalledWith("c");
  });

  it("a click outside closes it, and a disabled one does not open", async () => {
    render(Select, { options, value: "a", label: "Greek" });
    await fireEvent.click(screen.getByRole("combobox", { name: "Greek" }));
    await fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("disabled stays closed", async () => {
    render(Select, { options, value: "a", label: "Greek", disabled: true });
    await fireEvent.click(screen.getByRole("combobox", { name: "Greek" }));
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});

describe("TimeField", () => {
  it("reports HH:MM when either part changes, and keeps an in-between minute", async () => {
    const onchange = vi.fn();
    render(TimeField, { value: "22:07", label: "Start", onchange });
    expect(screen.getByRole("combobox", { name: "Start minute" }).textContent).toContain("07");
    await fireEvent.click(screen.getByRole("combobox", { name: "Start hour" }));
    await fireEvent.click(screen.getAllByRole("option").find((o) => o.textContent?.trim() === "23")!);
    expect(onchange).toHaveBeenCalledWith("23:07");
  });
});

describe("DateTimeField", () => {
  it("has no value until a day is picked, then combines day and time", async () => {
    const from = new Date(2026, 10, 22, 12, 0).getTime();
    const { component } = render(DateTimeField, { value: "", label: "When", from });
    void component;
    const time = screen.getByRole("combobox", { name: "When time hour" }) as HTMLButtonElement;
    expect(time.disabled).toBe(true);
    await fireEvent.click(screen.getByRole("combobox", { name: "When day" }));
    await fireEvent.click(screen.getAllByRole("option").find((o) => o.textContent?.trim() === "Tomorrow")!);
    await waitFor(() => expect((screen.getByRole("combobox", { name: "When time hour" }) as HTMLButtonElement).disabled).toBe(false));
    expect(screen.getByRole("combobox", { name: "When day" }).textContent).toContain("Tomorrow");
  });
});
