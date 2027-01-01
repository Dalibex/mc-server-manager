import { onScopeDispose, readonly, shallowRef, watch, type Ref } from "vue";
import { serverStates, type Server, type ServerState } from "./api";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** Keeps the state of each server up to date, by the path of the server. It stops while nobody
 * can see the window, unless `isNeeded`. */
export function useStates(servers: Readonly<Ref<Server[]>>, isNeeded: Readonly<Ref<boolean>>) {
  const states = shallowRef<ReadonlyMap<string, ServerState>>(new Map());

  async function update() {
    const asked = servers.value;
    if (!asked.length) return;
    let found: ServerState[];
    try {
      found = await serverStates(asked);
    } catch (error) {
      found = asked.map(() => ({
        state: "unknown",
        reason: { code: "other", detail: String(error) },
        port: null,
        control: "none",
        players: null,
        usage: null,
        delays: null,
        visits: [],
        savingIsOff: false,
        error: null,
        work: null,
        result: null,
        willStart: false,
        recovered: null,
      }));
    }
    // The list can change while the answer arrives
    if (asked !== servers.value) return;
    states.value = new Map(asked.map((server, index) => [server.path, found[index]]));
  }

  const polling = startPolling({
    task: update,
    pause: 2000,
    isVisible: async () => isNeeded.value || isWindowVisible(),
  });
  watch(servers, polling.now);
  window.addEventListener("focus", polling.now);
  onScopeDispose(() => {
    window.removeEventListener("focus", polling.now);
    polling.stop();
  });

  return { states: readonly(states), refreshStates: polling.now };
}
