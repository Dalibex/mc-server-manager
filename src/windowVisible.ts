import { getCurrentWindow } from "@tauri-apps/api/window";

/** Whether somebody can see the window. A minimized one still counts as visible for the page. */
export const isWindowVisible = async () =>
  !document.hidden && !(await getCurrentWindow().isMinimized().catch(() => false));
