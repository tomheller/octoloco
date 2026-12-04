// U7: whether the first-run wizard has been completed. A web-side flag kept in
// localStorage like the theme; every access is guarded.
export const FIRST_RUN_KEY = "octoloco.firstRunDone";

function defaultStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function firstRunDone(storage: Storage | null = defaultStorage()): boolean {
  try {
    return storage?.getItem(FIRST_RUN_KEY) === "1";
  } catch {
    return false;
  }
}

export function markFirstRunDone(storage: Storage | null = defaultStorage()): void {
  try {
    storage?.setItem(FIRST_RUN_KEY, "1");
  } catch {
    // blocked storage: the wizard may show again next launch
  }
}
