import { getCurrentWindow } from "@tauri-apps/api/window";
import { onScopeDispose, readonly, shallowRef } from "vue";

export const minimizeWindow = () => getCurrentWindow().minimize();
export const toggleMaximized = () => getCurrentWindow().toggleMaximize();
/** As the button of the system does: the app can ask something before it closes. */
export const closeWindow = () => getCurrentWindow().close();

/** The bar of a question begins with what the one of the window knows. */
let lastKnown = false;

/** Whether the window fills the screen. The system can change it too, and the page only notices that it
 * has another size. */
export function useMaximized() {
  const isMaximized = shallowRef(lastKnown);
  let lastLook = 0;
  async function look() {
    const own = ++lastLook;
    const found = await getCurrentWindow()
      .isMaximized()
      .catch(() => false);
    if (own === lastLook) isMaximized.value = lastKnown = found;
  }
  void look();
  const notice = () => void look();
  addEventListener("resize", notice);
  onScopeDispose(() => removeEventListener("resize", notice));
  return readonly(isMaximized);
}
