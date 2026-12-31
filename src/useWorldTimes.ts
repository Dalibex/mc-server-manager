import { computed, onScopeDispose, shallowRef, watch } from "vue";
import { worldTimes, type Server, type ServerState, type WorldTimes } from "./api";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** The game writes its world every five minutes. */
const PAUSE = 30_000;

/** How long the world of a server has run, and when it closed. `now` is in milliseconds. */
export function timesNow(
  times: WorldTimes | null,
  state: ServerState | undefined,
  now: number,
): { total: number; closed: number | null } | null {
  if (!times) return null;
  const { total, saved, lastLine } = times;
  // Since then, the game has counted more than what its file says
  const isRunning = state?.state === "running";
  const more = isRunning && saved !== null ? Math.max(0, now - saved * 1000) : 0;
  const closed = state?.state === "stopped" ? (lastLine ?? saved) : null;
  return { total: total * 1000 + more, closed: closed === null ? null : closed * 1000 };
}

export function useWorldTimes(
  server: () => Server,
  state: () => ServerState | undefined,
  now: () => number,
) {
  const times = shallowRef<WorldTimes | null>(null);

  async function update() {
    const asked = server();
    // Without a world that the app can read, the page shows nothing about it
    const found = asked.data === null ? null : await worldTimes(asked).catch(() => null);
    if (asked.path === server().path) times.value = found;
  }

  const polling = startPolling({ task: update, pause: PAUSE, isVisible: isWindowVisible });
  watch(
    () => [server().path, state()?.state],
    ([path], [before]) => {
      if (path !== before) times.value = null;
      polling.now();
    },
  );
  onScopeDispose(polling.stop);
  return computed(() => timesNow(times.value, state(), now()));
}
