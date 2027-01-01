import { shallowReadonly, shallowRef } from "vue";
import { savePanel, type PanelOrder } from "./api";
import { NO_ORDER } from "./panelOrder";

const current = shallowRef(NO_ORDER);
const failure = shallowRef<unknown>(null);
/** How the user orders the servers. The panel and the home page show the same. */
export const savedOrder = shallowReadonly(current);
/** Why the last change is only on the screen. */
export const orderFailure = shallowReadonly(failure);

/** Without the ones of the file, a change would write over them. */
let isRead = false;
/** What the core read when the app opened. */
export function setOrder(order: PanelOrder) {
  isRead = true;
  current.value = order;
}

/** Shows the change at once, because the user has just dropped something there. */
let saving: Promise<void> = Promise.resolve();
export function changeOrder(order: PanelOrder) {
  if (order === current.value) return;
  current.value = order;
  saving = saving.then(async () => {
    // Each save has the whole order, and a newer one waits
    if (order !== current.value) return;
    try {
      if (!isRead) throw "code:settingsNotRead";
      await savePanel(order);
      failure.value = null;
    } catch (reason) {
      failure.value = reason;
    }
  });
}
