import { computed, onScopeDispose, shallowRef, watch } from "vue";
import { onlinePlayers, type Server, type ServerState } from "./api";
import { withoutHidden, type OnlinePlayer } from "./players";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

/** Each question leaves two lines in the log of the server. */
const PAUSE = 30_000;

/**
 * Who is connected. The answer to the status request has the names, except the ones of the players
 * who hide them. Only then the app asks the server with a command.
 */
export function useOnlinePlayers(server: () => Server, state: () => ServerState | undefined) {
  const told = computed(() => withoutHidden(state()?.players?.names ?? []));
  const toldCount = computed(() => state()?.players?.online ?? null);
  /** It changes when somebody joins or leaves, and is null when there is nothing to ask. */
  const question = computed(() => {
    const now = state();
    if (now?.state !== "running" || now.control === "none") return null;
    const isComplete = toldCount.value !== null && toldCount.value <= told.value.length;
    return isComplete ? null : [server().path, toldCount.value, ...told.value].join();
  });

  const answer = shallowRef<{ path: string; players: readonly OnlinePlayer[] } | null>(null);

  async function ask() {
    const asked = server();
    if (question.value === null) return;
    // Without an answer, the page says that some names are missing
    const players = await onlinePlayers(asked).catch(() => null);
    if (asked.path === server().path) answer.value = players && { path: asked.path, players };
  }
  const polling = startPolling({ task: ask, pause: PAUSE, isVisible: isWindowVisible });
  watch(question, polling.now);
  onScopeDispose(polling.stop);

  const asked = computed(() =>
    question.value !== null && answer.value?.path === server().path ? answer.value.players : null,
  );
  const online = computed<readonly OnlinePlayer[]>(
    () => asked.value ?? told.value.map((name) => ({ name, uuid: null })),
  );
  const count = computed(() => toldCount.value ?? asked.value?.length ?? null);
  return { online, count };
}
