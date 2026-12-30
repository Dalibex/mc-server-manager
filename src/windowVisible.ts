import { getCurrentWindow } from "@tauri-apps/api/window";

/** Whether somebody can see the window. A minimized one still counts as visible for the page, and
 * one with the focus is never hidden. */
export const isWindowVisible = async () =>
  document.hasFocus() ||
  (!document.hidden && !(await getCurrentWindow().isMinimized().catch(() => false)));
