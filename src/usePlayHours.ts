import { onScopeDispose, shallowRef, watch } from "vue";
import { playerTimes, playHours, type PlayerTime, type PlayHour, type Server } from "./api";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** The core counts minutes. */
const HOURS_PAUSE = 60_000;
/** The game writes the time of its players every five minutes, and when one leaves. */
const TIMES_PAUSE = 5 * 60_000;
/** Each look at the times opens a file for each player of the world. */
const SHORTEST_TIMES_PAUSE = 30_000;

/** Who is connected. Some players hide their names, and the game gives 12 at most, any of them. */
export interface Connected {
  names: readonly string[];
  count: number;
}

const hasAllNames = ({ names, count }: Connected) => names.length === count;

/** Whether somebody has left between two looks at a server. */
export const hasLeft = (before: Connected, now: Connected) =>
  hasAllNames(before) && hasAllNames(now)
    ? before.names.some((name) => !now.names.includes(name))
    : now.count < before.count;

/** When people play on a server, and how long each one has played. Both are null until the app knows
 * them. `online` is null while nobody knows who is connected. */
export function usePlayHours(server: () => Server, online: () => Connected | null) {
  const hours = shallowRef<readonly PlayHour[] | null>(null);
  const times = shallowRef<readonly PlayerTime[] | null>(null);
  const timesError = shallowRef<unknown>(null);
  let lastRead = 0;

  async function readHours() {
    hours.value = await playHours(server());
  }

  async function readTimes() {
    // The world is in a volume of Docker
    if (server().data === null) return;
    lastRead = Date.now();
    try {
      times.value = await playerTimes(server());
      timesError.value = null;
    } catch (reason) {
      timesError.value = reason;
    }
  }

  const hoursPolling = startPolling({
    task: readHours,
    pause: HOURS_PAUSE,
    isVisible: isWindowVisible,
  });
  const timesPolling = startPolling({
    task: readTimes,
    pause: TIMES_PAUSE,
    isVisible: isWindowVisible,
  });

  let before: Connected = { names: [], count: 0 };
  let waiting: ReturnType<typeof setTimeout> | undefined;
  watch(
    online,
    (now) => {
      if (!now) return;
      const isNews = hasLeft(before, now);
      before = now;
      if (!isNews) return;
      clearTimeout(waiting);
      const pause = Math.max(0, lastRead + SHORTEST_TIMES_PAUSE - Date.now());
      waiting = setTimeout(timesPolling.now, pause);
    },
    { immediate: true },
  );
  onScopeDispose(() => {
    clearTimeout(waiting);
    hoursPolling.stop();
    timesPolling.stop();
  });
  return { hours, times, timesError };
}
