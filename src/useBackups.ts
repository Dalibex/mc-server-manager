import { onScopeDispose, readonly, shallowRef, watch } from "vue";
import { listBackups, type Backup, type Server, type ServerState } from "./api";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** Another program can also create backups, or delete them. */
const PAUSE = 60_000;

/** The backups of the server on the screen, with the newest one first. They are undefined until the
 * app has looked, and null if it could not. */
export function useBackups(server: () => Server, state: () => ServerState | undefined) {
  const backups = shallowRef<readonly Backup[] | null>();
  async function look() {
    backups.value = await listBackups(server()).catch(() => null);
  }
  const polling = startPolling({ task: look, pause: PAUSE, isVisible: isWindowVisible });
  // A small backup can begin and end between two checks, and only its result tells it
  watch([() => Boolean(state()?.work), () => state()?.result?.time], polling.now);
  onScopeDispose(polling.stop);
  return readonly(backups);
}
