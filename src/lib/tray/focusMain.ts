// Shows and focuses the main window from the tray popover (N9).
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";

export async function focusMainWindow(): Promise<void> {
  const main = await WebviewWindow.getByLabel("main");
  await main?.show();
  await main?.setFocus();
}
