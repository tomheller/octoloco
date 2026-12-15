// Test helper: drives the styled Select the way a person does.
import { fireEvent, screen, within } from "@testing-library/svelte";

/** Opens the menu named `label` and picks the option with this value. */
export async function pick(label: string, value: string) {
  await fireEvent.click(await screen.findByRole("combobox", { name: label }));
  const list = screen.getByRole("listbox", { name: label });
  const option = Array.from(list.querySelectorAll<HTMLElement>("[role=option]")).find((o) => o.dataset.value === value);
  if (!option) throw new Error(`no option ${value} in ${label}`);
  await fireEvent.click(option);
}

/** The options of the menu named `label`, as [value, text] pairs. */
export async function optionsOf(label: string): Promise<string[][]> {
  await fireEvent.click(screen.getByRole("combobox", { name: label }));
  const list = screen.getByRole("listbox", { name: label });
  const out = within(list)
    .getAllByRole("option")
    .map((o) => [o.dataset.value ?? "", o.textContent?.trim() ?? ""]);
  await fireEvent.keyDown(screen.getByRole("combobox", { name: label }), { key: "Escape" });
  return out;
}
