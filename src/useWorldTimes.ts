import { computed, onScopeDispose, shallowRef, watch } from "vue";
import { worldTimes, type Server, type ServerState, type WorldTimes } from "./api";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

const PAUSE = 30_000;
/** The game writes its world every five minutes. After that, it is paused without players. */
const LONGEST_WITHOUT_SAVE = 5 * 60_000 + PAUSE;

/** What the game has counted since its last save, in milliseconds. That save can be from before the
 * server was `ready`, and the time to load does not count. */
export function sinceSave(times: WorldTimes, ready: number, now: number): number {
  if (times.saved === null) return 0;
  return Math.max(0, Math.min(now - Math.max(times.saved * 1000, ready), LONGEST_WITHOUT_SAVE));
}

/** How long the world of a server has run, and when it closed. `more` is what the file does not say
 * yet. */
export function timesNow(
  times: WorldTimes | null,
  state: ServerState | undefined,
  more: number,
): { total: number; closed: number | null } | null {
  if (!times) return null;
  const { total, saved, lastLine } = times;
  const closed = state?.state === "stopped" ? (lastLine ?? saved) : null;
  return { total: total * 1000 + more, closed: closed === null ? null : closed * 1000 };
}

/** It stays while the user looks at another server or at the home page. Each map is by path. */
export interface TimesMemory {
  /** When the page saw that each server was ready. */
  readyTimes: Map<string, number>;
  /** The last total of each server on the screen. A pause without players counts here until the next
   * save says otherwise, and the total must not go back then. */
  shown: Map<string, number>;
}
export const timesMemory = (): TimesMemory => ({ readyTimes: new Map(), shown: new Map() });
const ofTheApp = timesMemory();

export function useWorldTimes(
  server: () => Server,
  state: () => ServerState | undefined,
  now: () => number,
  { readyTimes, shown }: TimesMemory = ofTheApp,
) {
  const times = shallowRef<WorldTimes | null>(null);
  /** It stays while the server closes, until the file has the new total. */
  const more = shallowRef(0);

  async function update() {
    const asked = server();
    // Without a world that the app can read, the page shows nothing about it
    const found = asked.data === null ? null : await worldTimes(asked).catch(() => null);
    if (asked.path !== server().path) return;
    if (found?.saved !== times.value?.saved) more.value = 0;
    times.value = found;
    count();
    neverGoBack();
  }

  function neverGoBack() {
    if (!times.value) return;
    const { path } = server();
    // The world of the backup can be older, and the file still has the one of before
    if (state()?.work?.kind === "restore") {
      shown.delete(path);
      return;
    }
    const total = times.value.total * 1000;
    more.value = Math.max(more.value, (shown.get(path) ?? 0) - total);
    shown.set(path, total + more.value);
  }

  function count() {
    const current = state();
    if (!times.value || current?.state !== "running") return;
    const ready = readyTimes.get(server().path) ?? 0;
    const started = (current.usage?.started ?? 0) * 1000;
    // Nobody saw when it was ready. The total waits for the next save, so that it never goes back.
    const isUnknown = ready < started && (times.value.saved ?? 0) * 1000 < started;
    more.value = isUnknown ? 0 : sinceSave(times.value, ready, now());
  }
  watch(now, () => {
    count();
    neverGoBack();
  });

  const polling = startPolling({ task: update, pause: PAUSE, isVisible: isWindowVisible });
  watch(
    // A restore changes the world, and the server is stopped all the time
    () => [server().path, state()?.state, Boolean(state()?.work)],
    ([path, status], [before, earlier]) => {
      // The world of the backup can be older
      if (state()?.work?.kind === "restore") {
        shown.delete(server().path);
        more.value = 0;
      }
      if (path !== before) {
        times.value = null;
        more.value = 0;
      } else if (status === "running" && earlier === "starting") {
        readyTimes.set(server().path, now());
      }
      polling.now();
    },
  );
  onScopeDispose(polling.stop);
  return computed(() => timesNow(times.value, state(), more.value));
}
