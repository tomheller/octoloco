// Theme choices for Settings (U34): System, Forced Light and Forced Dark.
// Picking one sets data-theme on <html> at once (applyTheme) and saves it; no
// reload or restart is involved. The saved choice is read back with loadTheme,
// so the same setting drives the first paint and the Settings control.
import { applyTheme, loadTheme, saveTheme, THEMES, type ThemeChoice } from "./theme";

export interface ThemeOption {
  value: ThemeChoice;
  label: string;
}

const LABELS: Record<ThemeChoice, string> = {
  system: "System",
  light: "Forced Light",
  dark: "Forced Dark",
};

/** The options Settings lists, in order: System, Forced Light, Forced Dark. */
export const THEME_OPTIONS: readonly ThemeOption[] = THEMES.map((value) => ({ value, label: LABELS[value] }));

export interface ThemeSettingsOptions {
  storage?: Storage | null;
  root?: HTMLElement;
}

export interface ThemeSettings {
  /** Svelte store contract: called now and after every change. */
  subscribe(run: (choice: ThemeChoice) => void): () => void;
  get(): ThemeChoice;
  /** Applies and saves a choice immediately; an unknown value is refused (false). */
  select(choice: unknown): boolean;
}

function isChoice(v: unknown): v is ThemeChoice {
  return THEMES.includes(v as ThemeChoice);
}

/** Reads the saved choice, applies it to the root now, and returns the controller. */
export function createThemeSettings(opts: ThemeSettingsOptions = {}): ThemeSettings {
  const root = opts.root ?? document.documentElement;
  const storage = opts.storage === undefined ? undefined : opts.storage;
  const read = () => (storage === undefined ? loadTheme() : loadTheme(storage));
  const save = (c: ThemeChoice) => (storage === undefined ? saveTheme(c) : saveTheme(c, storage));

  let current = read();
  applyTheme(current, root);
  const subs = new Set<(c: ThemeChoice) => void>();

  return {
    subscribe(run) {
      subs.add(run);
      run(current);
      return () => {
        subs.delete(run);
      };
    },
    get: () => current,
    select(choice) {
      if (!isChoice(choice)) return false;
      current = choice;
      applyTheme(choice, root);
      save(choice);
      for (const run of [...subs]) {
        try {
          run(choice);
        } catch {
          // a broken subscriber never stops the others
        }
      }
      return true;
    },
  };
}
