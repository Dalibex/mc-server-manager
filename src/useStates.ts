import { onScopeDispose, readonly, shallowRef, watch, type Ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { serverStates, type Server, type ServerState } from "./api";
import { startPolling } from "./polling";

/** Keeps the state of each server up to date, by the path of the server. */
export function useStates(servers: Readonly<Ref<Server[]>>) {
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
        error: null,
      }));
    }
    // The list can change while the answer arrives
    if (asked !== servers.value) return;
    states.value = new Map(asked.map((server, index) => [server.path, found[index]]));
  }

  const polling = startPolling({
    task: update,
    pause: 2000,
    // A minimized window still counts as visible for the page
    isVisible: async () =>
      !document.hidden && !(await getCurrentWindow().isMinimized().catch(() => false)),
  });
  watch(servers, polling.now);
  window.addEventListener("focus", polling.now);
  onScopeDispose(() => {
    window.removeEventListener("focus", polling.now);
    polling.stop();
  });

  return { states: readonly(states), refreshStates: polling.now };
}
