import { computed, onScopeDispose, shallowRef } from "vue";
import {
  deleteTask,
  saveStartAgain,
  saveTask,
  serverTasks,
  type Server,
  type ServerTasks,
  type StartAgain,
  type Task,
} from "./api";
import { useErrorText } from "./errors";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** The tasks of one server. They change by themselves when the app does them, so it looks again
 * every few seconds. */
export function useTasks(server: Server) {
  const errorText = useErrorText();
  const plan = shallowRef<ServerTasks | null>(null);
  /** The app also looks by itself, and that does not delete the error of what the user did. */
  const changeError = shallowRef<string | null>(null);
  const readError = shallowRef<string | null>(null);
  /** How many changes there have been. */
  let changes = 0;

  async function load() {
    const before = changes;
    try {
      const found = await serverTasks(server);
      // An answer from before a change is old
      if (before === changes) plan.value = found;
      readError.value = null;
    } catch (reason) {
      readError.value = errorText(reason);
    }
  }

  /** Each change waits for the one before, so that the last answer is the newest one. */
  let turn: Promise<unknown> = Promise.resolve();
  /** Returns whether it went well. */
  function change(action: () => Promise<ServerTasks>): Promise<boolean> {
    changes++;
    changeError.value = null;
    const saving = turn.then(async () => {
      try {
        plan.value = await action();
        return true;
      } catch (reason) {
        changeError.value = errorText(reason);
        return false;
      } finally {
        // The app can have looked in the middle
        changes++;
      }
    });
    turn = saving;
    return saving;
  }

  const polling = startPolling({ task: load, pause: 5000, isVisible: isWindowVisible });
  onScopeDispose(polling.stop);

  return {
    plan: computed(() => plan.value),
    error: computed(() => changeError.value ?? readError.value),
    save: (task: Task) => change(() => saveTask(server, task)),
    remove: (id: string) => change(() => deleteTask(server, id)),
    saveStartAgain: (startAgain: StartAgain) => change(() => saveStartAgain(server, startAgain)),
  };
}
