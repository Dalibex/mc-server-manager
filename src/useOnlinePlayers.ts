import { computed, onScopeDispose, shallowRef, watch, type ShallowRef } from "vue";
import { onlinePlayers, type Server, type ServerState } from "./api";
import { withoutHidden, type OnlinePlayer } from "./players";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** The shortest time between two questions, because each one leaves two lines in the log of the
 * server. */
const PAUSE = 30_000;

/** It stays while the user looks at another server or at the home page. Each map is by path. */
export interface PlayersMemory {
  /** The last answer of each server, because the user can come back before the next question. */
  answers: ShallowRef<ReadonlyMap<string, readonly OnlinePlayer[] | null>>;
  lastTimes: Map<string, number>;
}
export const playersMemory = (): PlayersMemory => ({
  answers: shallowRef(new Map()),
  lastTimes: new Map(),
});
const ofTheApp = playersMemory();

/**
 * Who is connected. The answer to the status request has the names, except the ones of the players
 * who hide them. Only then the app asks the server with a command.
 */
export function useOnlinePlayers(
  server: () => Server,
  state: () => ServerState | undefined,
  { answers, lastTimes }: PlayersMemory = ofTheApp,
) {
  const told = computed(() => withoutHidden(state()?.players?.names ?? []));
  const toldCount = computed(() => state()?.players?.online ?? null);
  /** It changes when somebody joins or leaves, and is null when there is nothing to ask. The game
   * changes the order of the names all the time. */
  const question = computed(() => {
    const now = state();
    if (now?.state !== "running" || now.control === "none") return null;
    const isComplete = toldCount.value !== null && toldCount.value <= told.value.length;
    return isComplete ? null : [server().path, toldCount.value, ...[...told.value].sort()].join();
  });

  const isTooSoon = () => Date.now() - (lastTimes.get(server().path) ?? -PAUSE) < PAUSE;

  async function ask() {
    const asked = server();
    lastTimes.set(asked.path, Date.now());
    // Without an answer, the page says that some names are missing
    const players = await onlinePlayers(asked).catch(() => null);
    answers.value = new Map(answers.value).set(asked.path, players);
  }
  // It looks often, so that somebody who joins does not wait for a whole pause more
  const isNeeded = async () => question.value !== null && !isTooSoon() && isWindowVisible();
  const polling = startPolling({ task: ask, pause: 2000, isVisible: isNeeded });
  watch(question, polling.now);
  onScopeDispose(polling.stop);

  const asked = computed(() =>
    question.value === null ? null : (answers.value.get(server().path) ?? null),
  );
  const online = computed<readonly OnlinePlayer[]>(
    () => asked.value ?? told.value.map((name) => ({ name, uuid: null })),
  );
  const count = computed(() => toldCount.value ?? asked.value?.length ?? null);
  return { online, count };
}
