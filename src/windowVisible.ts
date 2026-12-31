import { getCurrentWindow } from "@tauri-apps/api/window";

/** Whether somebody can see the window. A minimized or hidden one can still count as visible for the
 * page, and one with the focus is never hidden. */
export async function isWindowVisible() {
  if (document.hasFocus()) return true;
  if (document.hidden) return false;
  const window = getCurrentWindow();
  const isMinimized = await window.isMinimized().catch(() => false);
  return !isMinimized && (await window.isVisible().catch(() => true));
}
