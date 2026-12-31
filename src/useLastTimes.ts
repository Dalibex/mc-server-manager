import { readonly, shallowRef, watch } from "vue";
import { listBackups, looksClosed, worldTimes, type Server, type ServerState } from "./api";
import { timesNow } from "./useWorldTimes";

/** In milliseconds. */
export interface LastTimes {
  closed: number | null;
  /** It is null when the app could not look for them. */
  backup: number | "none" | null;
}

/** When each stopped server closed, and when its last backup was, by its path. It looks again when a
 * server closes and when a backup or a restore ends. */
export function useLastTimes(
  servers: () => readonly Server[],
  states: () => ReadonlyMap<string, ServerState>,
) {
  const times = shallowRef<ReadonlyMap<string, LastTimes>>(new Map());
  /** The state of the stopped servers that the app has already asked about. */
  const asked = new Map<string, ServerState["state"]>();

  async function look(server: Server, state: ServerState) {
    const [world, backups] = await Promise.all([
      server.data === null ? null : worldTimes(server).catch(() => null),
      listBackups(server).catch(() => null),
    ]);
    const newest = backups && Math.max(0, ...backups.map(({ modified }) => modified));
    times.value = new Map(times.value).set(server.path, {
      closed: timesNow(world, state, 0)?.closed ?? null,
      backup: newest === null ? null : newest * 1000 || "none",
    });
  }

  watch(
    [servers, states],
    ([list, current], [before]) => {
      if (list !== before) asked.clear();
      for (const server of list) {
        const state = current.get(server.path);
        if (!state || !looksClosed(state) || state.work) asked.delete(server.path);
        else if (asked.get(server.path) !== state.state) {
          asked.set(server.path, state.state);
          void look(server, state);
        }
      }
    },
    { immediate: true },
  );
  return readonly(times);
}
