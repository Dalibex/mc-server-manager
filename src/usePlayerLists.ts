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
  const error = shallowRef<string | null>(null);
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
  }

  async function run(action: () => Promise<void>) {
    error.value = null;
    isBusy.value = true;
    try {
      await action();
    } catch (reason) {
      error.value = errorText(reason);
    }
    isBusy.value = false;
  }

  /** The server writes its files a moment after the command. */
  const send = (command: string) =>
    run(async () => {
      await sendCommand(server(), command);
      await new Promise((resolve) => setTimeout(resolve, 1000));
      await read();
    });

  const has = (list: ListName, name: string) =>
    lists.value?.[list].some((other) => other.toLowerCase() === name.toLowerCase()) ?? false;

  /** Returns whether the player is in the list now. Without the files, nobody can check it. */
  async function add(list: ListName, name: string) {
    await send(`${COMMANDS[list].add} ${name}`);
    if (error.value) return false;
    if (!lists.value) return true;
    const isThere = has(list, name);
    if (!isThere) error.value = t("access.notAdded", { name });
    return isThere;
  }

  const remove = (list: ListName, name: string) => send(`${COMMANDS[list].remove} ${name}`);

  onMounted(() => run(read));
  // The server creates its files the first time that it starts
  watch(
    () => state()?.state,
    () => run(read),
  );

  return { lists, isWhitelistOn, error, isBusy, canChange, has, add, remove, send };
}
