// Shows and focuses the main window from the tray popover (N9). The tray
// window's capability (src-tauri/capabilities/default.json) grants
// core:window:allow-show and core:window:allow-set-focus for this.
import { Window } from "@tauri-apps/api/window";

export async function focusMainWindow(): Promise<void> {
  const main = await Window.getByLabel("main");
  await main?.show();
  await main?.setFocus();
}
