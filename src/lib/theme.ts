// Theme choice (U20): data-theme on <html> forces light or dark; "system"
// removes it so design/tokens.css follows the OS. The choice is kept in
// localStorage; every storage access is guarded so a throwing or missing
// storage still lets the theme switch.

export type ThemeChoice = "light" | "dark" | "system";

export const THEME_KEY = "octoloco.theme";
export const THEMES: readonly ThemeChoice[] = ["system", "light", "dark"];

function isChoice(v: unknown): v is ThemeChoice {
  return v === "light" || v === "dark" || v === "system";
}

function defaultStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function loadTheme(storage: Storage | null = defaultStorage()): ThemeChoice {
  try {
    const v = storage?.getItem(THEME_KEY);
    return isChoice(v) ? v : "system";
  } catch {
    return "system";
  }
}

export function saveTheme(choice: ThemeChoice, storage: Storage | null = defaultStorage()): void {
  try {
    storage?.setItem(THEME_KEY, choice);
  } catch {
    // Storage full, blocked or throwing: the theme still applies this session.
  }
}

export function applyTheme(choice: ThemeChoice, root: HTMLElement = document.documentElement): void {
  if (choice === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", choice);
}

/** Applies and persists a choice. */
export function setTheme(choice: ThemeChoice, storage: Storage | null = defaultStorage()): void {
  const c = isChoice(choice) ? choice : "system";
  applyTheme(c);
  saveTheme(c, storage);
}

export function nextTheme(choice: ThemeChoice): ThemeChoice {
  const i = THEMES.indexOf(choice);
  return THEMES[(i + 1) % THEMES.length];
}
