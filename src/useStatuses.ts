import { onScopeDispose, readonly, shallowRef, watch, type Ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { serverStatuses, type Server, type Status } from "./api";
import { startPolling } from "./polling";

/** Keeps the status of each server up to date, by the path of the server. */
export function useStatuses(servers: Readonly<Ref<Server[]>>) {
  const statuses = shallowRef<ReadonlyMap<string, Status>>(new Map());

  async function update() {
    const asked = servers.value;
    if (!asked.length) return;
    let found: Status[];
    try {
      found = await serverStatuses(asked);
    } catch (error) {
      found = asked.map(() => ({
        state: "unknown",
        reason: { code: "other", detail: String(error) },
      }));
    }
    // The list can change while the answer arrives
    if (asked !== servers.value) return;
    statuses.value = new Map(asked.map((server, index) => [server.path, found[index]]));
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

  return readonly(statuses);
}
