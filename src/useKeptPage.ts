import { watch } from "vue";
import { keepPage, showWindow } from "./api";
import { isWindowVisible } from "./windowVisible";

interface Options {
  /** The page does something that is not in the core, such as a restart. */
  isWorking: () => boolean;
  /** That work is about a server that starts or stops. */
  isRestarting: () => boolean;
  hasDrafts: () => boolean;
  /** An error or a question waits for the user. */
  hasProblem: () => boolean;
  /** How many there have been. */
  problemCount: () => number;
}

/** Tells the app what the page would lose without its window, and opens a hidden window when the user
 * has something new to read. */
export function useKeptPage(options: Options) {
  const { isWorking, isRestarting, hasDrafts, hasProblem, problemCount } = options;
  /** The problems that already had their window. */
  let shown = 0;

  async function tellTheApp() {
    const count = problemCount();
    // The window must be open before the app knows that the page has ended
    if (hasProblem() && count > shown && !(await isWindowVisible())) await showWindow();
    shown = count;
    await keepPage({
      hasDrafts: hasDrafts(),
      hasProblem: hasProblem(),
      isWorking: isWorking(),
      isRestarting: isRestarting(),
    });
  }

  /** One at a time, because the last one to arrive counts. */
  let telling = Promise.resolve();
  watch(
    [isWorking, isRestarting, hasDrafts, hasProblem, problemCount],
    () => void (telling = telling.then(tellTheApp).catch(() => undefined)),
    { immediate: true },
  );
}
