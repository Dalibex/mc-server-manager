import { onScopeDispose, readonly, shallowRef, watch } from "vue";
import { listBackups, type Backup, type Server, type ServerState } from "./api";
import { readLaunchOptions } from "./launchSettings";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** Another program can also create backups, or delete them. */
const PAUSE = 60_000;

/** The backups of the server on the screen, with the newest one first. They are undefined until the
 * app has looked, and null if it could not. */
export function useBackups(server: () => Server, state: () => ServerState | undefined) {
  const backups = shallowRef<readonly Backup[] | null>();
  /** Whether the app creates them by itself. The option is in another tab, so this page begins again
   * after a change. */
  const areAutomatic = shallowRef<boolean>();
  async function readOption() {
    const { settings } = await readLaunchOptions(server());
    return settings.backups.everyMinutes !== null;
  }
  async function look() {
    const [found, option] = await Promise.all([
      listBackups(server()).catch(() => null),
      areAutomatic.value ?? readOption().catch(() => false),
    ]);
    areAutomatic.value = option;
    backups.value = found;
  }
  const polling = startPolling({ task: look, pause: PAUSE, isVisible: isWindowVisible });
  // A small backup can begin and end between two checks, and only its result tells it
  watch([() => Boolean(state()?.work), () => state()?.result?.time], polling.now);
  onScopeDispose(polling.stop);
  return { backups: readonly(backups), areAutomatic: readonly(areAutomatic) };
}
