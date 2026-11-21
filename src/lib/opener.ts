// Open-in-browser (U12): hands a web URL to the OS default browser through
// the Tauri opener plugin's open_url command. The app window never navigates:
// callers pass this (or a test double) instead of following a link or calling
// window.open. Only http and https URLs are handed over; anything else is
// refused without a call.
import { invoke } from "@tauri-apps/api/core";

export type OpenUrl = (url: string) => Promise<boolean>;

/** True for an absolute http(s) URL. */
export function isWebUrl(url: string | null | undefined): url is string {
  if (typeof url !== "string" || url.trim() === "") return false;
  try {
    const u = new URL(url);
    return u.protocol === "https:" || u.protocol === "http:";
  } catch {
    return false;
  }
}

/** Opens `url` in the default browser; false when refused or the call fails. */
export const openExternal: OpenUrl = async (url) => {
  if (!isWebUrl(url)) return false;
  try {
    await invoke("plugin:opener|open_url", { url });
    return true;
  } catch {
    return false;
  }
};
