// How the user likes diffs shown, kept on this machine.
import type { Mode } from "./diff";

export type ImageMode = "side" | "onion" | "swipe" | "pixels";
export type Order = "folders" | "reading";
export interface ReviewPrefs {
  mode: Mode;
  hideWhitespace: boolean;
  image: ImageMode;
  /** How the files are listed (U71). */
  order: Order;
}

const KEY = "octoloco.review.view";
const MODES: readonly Mode[] = ["unified", "split"];
export const IMAGE_MODES: readonly ImageMode[] = ["side", "onion", "swipe", "pixels"];

export function loadPrefs(): ReviewPrefs {
  let p: Partial<Record<keyof ReviewPrefs, unknown>> = {};
  try {
    p = (JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {}) as typeof p;
  } catch {
    // unreadable or no storage: the defaults
  }
  return {
    mode: MODES.find((m) => m === p.mode) ?? "unified",
    hideWhitespace: p.hideWhitespace === true,
    image: IMAGE_MODES.find((m) => m === p.image) ?? "side",
    order: p.order === "reading" ? "reading" : "folders",
  };
}

export function savePrefs(p: ReviewPrefs) {
  try {
    localStorage.setItem(KEY, JSON.stringify(p));
  } catch {
    // no storage: the choice lasts until the window closes
  }
}
