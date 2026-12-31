import { computed, onMounted, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
  gameOptions,
  playerLists,
  sendCommand,
  type PlayerLists,
  type Server,
  type ServerState,
} from "./api";
import { useErrorText } from "./errors";

export const LISTS = ["whitelist", "operators", "banned"] as const;
export type ListName = (typeof LISTS)[number];

/** The commands of the game for each list. */
const COMMANDS = {
  whitelist: { add: "whitelist add", remove: "whitelist remove" },
  operators: { add: "op", remove: "deop" },
  banned: { add: "ban", remove: "pardon" },
} as const;

/** The names that a command can have. With the Geyser plugin, some start with a dot or a star. */
export const NAME_PATTERN = "[.*]?[A-Za-z0-9_]{1,16}";
export const isPlayerName = (name: string) => new RegExp(`^${NAME_PATTERN}$`).test(name);

/** How many times the app looks for a change in the files, once each second. A busy server needs
 * some seconds to write them. */
const MOST_LOOKS = 8;

/** A player with a real account and an offline one is there twice. */
const withoutRepeated = (names: readonly string[]) => [
  ...new Map(names.map((name) => [name.toLowerCase(), name])).values(),
];

/** The lists of players of a server. They change through commands of the game. */
export function usePlayerLists(server: () => Server, state: () => ServerState | undefined) {
  const { t } = useI18n();
  const errorText = useErrorText();
  const lists = shallowRef<PlayerLists | null>(null);
  const isWhitelistOn = shallowRef<boolean | null>(null);
  /** The page also reads by itself, and that does not delete the error of what the user did. */
  const actionError = shallowRef<string | null>(null);
  const readError = shallowRef<string | null>(null);
  const error = computed(() => actionError.value ?? readError.value);
  const isBusy = shallowRef(false);
  const canChange = computed(() => state()?.state === "running" && state()?.control !== "none");

  async function read() {
    if (server().data === null) return;
    const found = await playerLists(server());
    lists.value = {
      whitelist: withoutRepeated(found.whitelist),
      operators: withoutRepeated(found.operators),
      banned: withoutRepeated(found.banned),
    };
    const whitelist = (await gameOptions(server()))["white-list"];
    isWhitelistOn.value = whitelist === undefined ? null : whitelist === "true";
    readError.value = null;
  }
  const readAgain = () =>
    void read().catch((reason: unknown) => (readError.value = errorText(reason)));

  /** The server writes its files a moment after the command. */
  async function send(command: string, isDone = () => true) {
    actionError.value = null;
    isBusy.value = true;
    try {
      await sendCommand(server(), command);
      let looks = 0;
      do {
        await new Promise((resolve) => setTimeout(resolve, 1000));
        await read();
        looks++;
      } while (!isDone() && looks < MOST_LOOKS);
    } catch (reason) {
      actionError.value = errorText(reason);
    }
    isBusy.value = false;
  }

  const has = (list: ListName, name: string) =>
    lists.value?.[list].some((other) => other.toLowerCase() === name.toLowerCase()) ?? false;

  /** Returns whether the player is in the list now. Without the files, nobody can check it. */
  async function add(list: ListName, name: string) {
    const isThere = () => !lists.value || has(list, name);
    await send(`${COMMANDS[list].add} ${name}`, isThere);
    if (actionError.value) return false;
    if (!isThere()) actionError.value = t("access.notAdded", { name });
    return isThere();
  }

  async function remove(list: ListName, name: string) {
    const isGone = () => !has(list, name);
    await send(`${COMMANDS[list].remove} ${name}`, isGone);
    if (!actionError.value && !isGone()) actionError.value = t("access.notRemoved", { name });
  }

  async function switchWhitelist() {
    const wanted = !isWhitelistOn.value;
    const isDone = () => isWhitelistOn.value === null || isWhitelistOn.value === wanted;
    await send(`whitelist ${wanted ? "on" : "off"}`, isDone);
    if (!actionError.value && !isDone()) actionError.value = t("access.notSwitched");
  }

  onMounted(readAgain);
  // The server creates its files the first time that it starts
  watch(() => state()?.state, readAgain);

  return {
    lists,
    isWhitelistOn,
    error,
    isBusy,
    canChange,
    has,
    add,
    remove,
    switchWhitelist,
    send: (command: string) => send(command),
  };
}
