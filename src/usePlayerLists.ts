import { computed, onMounted, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
  addToWhitelist,
  changeGameOptions,
  gameOptions,
  playerLists,
  removeFromWhitelist,
  sendCommand,
  type GameOptions,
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
/** Without the server, nobody knows the identifier of a player of the Geyser plugin. */
export const ACCOUNT_PATTERN = "[A-Za-z0-9_]{1,16}";
export const isPlayerName = (name: string) => new RegExp(`^${NAME_PATTERN}$`).test(name);

/** How many times the app looks for a change in the files, once each second. A busy server needs
 * some seconds to write them. */
const MOST_LOOKS = 8;

/** The game takes any other text as no. */
const isYes = (value: string) => value.toLowerCase() === "true";

/** The lists of players of a server. They change through commands of the game, and the whitelist of
 * a closed server through its files. */
export function usePlayerLists(server: () => Server, state: () => ServerState | undefined) {
  const { t } = useI18n();
  const errorText = useErrorText();
  /** The names as they are in the files. */
  const found = shallowRef<PlayerLists | null>(null);
  const options = shallowRef<GameOptions | null>(null);
  const isWhitelistOn = computed(() => {
    const value = options.value?.["white-list"];
    return value === undefined ? null : isYes(value);
  });
  /** The server creates its options the first time that it starts. */
  const hasNoSwitch = computed(
    () => options.value !== null && options.value["white-list"] === undefined,
  );
  /** Whether the server asks Mojang for the identifier of each player. */
  const checksAccounts = computed(
    () => options.value && isYes(options.value["online-mode"] ?? "true"),
  );
  /** Without account check, the same name with other capital letters is another player. */
  const keyOf = (name: string) => (checksAccounts.value === false ? name : name.toLowerCase());
  /** A player with a real account and an offline one is there twice. */
  const withoutRepeated = (names: readonly string[]) => [
    ...new Map(names.map((name) => [keyOf(name), name])).values(),
  ];
  const lists = computed<PlayerLists | null>(
    () =>
      found.value && {
        whitelist: withoutRepeated(found.value.whitelist),
        operators: withoutRepeated(found.value.operators),
        banned: withoutRepeated(found.value.banned),
      },
  );
  /** The page also reads by itself, and that does not delete the error of what the user did. */
  const actionError = shallowRef<string | null>(null);
  const readError = shallowRef<string | null>(null);
  const error = computed(() => actionError.value ?? readError.value);
  const isBusy = shallowRef(false);
  /** The server has received the command that reads its whitelist again. */
  const isReloaded = shallowRef(false);
  const canChange = computed(() => state()?.state === "running" && state()?.control !== "none");
  /** Whether the app can write the files. With Docker, the image would write `server.properties`
   * again. */
  const isClosed = computed(
    () => state()?.state === "stopped" && server().runtime === "native" && server().data !== null,
  );
  /** The core changes no file during a backup or a restore. */
  const canEditFiles = computed(() => isClosed.value && !state()?.work);
  const canChangeList = (list: ListName) =>
    canChange.value || (list === "whitelist" && canEditFiles.value);

  async function read() {
    if (server().data === null) return;
    found.value = await playerLists(server());
    options.value = await gameOptions(server());
    readError.value = null;
  }
  const readAgain = () =>
    void read().catch((reason: unknown) => (readError.value = errorText(reason)));

  /** Does what the user asked for, and returns whether it went well. */
  async function run(task: () => Promise<void>) {
    actionError.value = null;
    isReloaded.value = false;
    isBusy.value = true;
    try {
      await task();
    } catch (reason) {
      actionError.value = errorText(reason);
    }
    isBusy.value = false;
    return actionError.value === null;
  }

  /** The server writes its files a moment after the command. */
  const send = (command: string, isDone = () => true) =>
    run(async () => {
      await sendCommand(server(), command);
      let looks = 0;
      do {
        await new Promise((resolve) => setTimeout(resolve, 1000));
        await read();
        looks++;
      } while (!isDone() && looks < MOST_LOOKS);
    });

  /** The core has written the files when it answers. */
  const edit = (change: () => Promise<void>) =>
    run(async () => {
      await change();
      await read();
    });

  const has = (list: ListName, name: string) =>
    lists.value?.[list].some((other) => keyOf(other) === keyOf(name)) ?? false;

  /** Returns whether the player is in the list now. Without the files, nobody can check it. */
  async function add(list: ListName, name: string) {
    if (list === "whitelist" && canEditFiles.value) {
      return edit(() => addToWhitelist(server(), name));
    }
    /** The game can write the name that it remembers, with other capital letters. */
    const before = new Set(found.value?.[list]);
    const isNew = (other: string) =>
      !before.has(other) && other.toLowerCase() === name.toLowerCase();
    const isThere = () => !found.value || has(list, name) || found.value[list].some(isNew);
    if (!(await send(`${COMMANDS[list].add} ${name}`, isThere))) return false;
    if (!isThere()) actionError.value = t("access.notAdded", { name });
    return isThere();
  }

  async function remove(list: ListName, name: string) {
    if (list === "whitelist" && canEditFiles.value) {
      await edit(() => removeFromWhitelist(server(), name));
      return;
    }
    const isGone = () => !has(list, name);
    const isSent = await send(`${COMMANDS[list].remove} ${name}`, isGone);
    if (isSent && !isGone()) actionError.value = t("access.notRemoved", { name });
  }

  async function switchWhitelist() {
    const wanted = !isWhitelistOn.value;
    if (canEditFiles.value) {
      await edit(() => changeGameOptions(server(), { "white-list": String(wanted) }));
      return;
    }
    const isDone = () => isWhitelistOn.value === null || isWhitelistOn.value === wanted;
    const isSent = await send(`whitelist ${wanted ? "on" : "off"}`, isDone);
    if (isSent && !isDone()) actionError.value = t("access.notSwitched");
  }

  /** For a file that the user has changed with another program. */
  async function reloadWhitelist() {
    isReloaded.value = await send("whitelist reload");
  }

  onMounted(readAgain);
  // The server creates its files the first time that it starts
  watch(
    () => state()?.state,
    () => {
      isReloaded.value = false;
      readAgain();
    },
  );

  return {
    lists,
    isWhitelistOn,
    hasNoSwitch,
    checksAccounts,
    error,
    isBusy,
    isReloaded,
    canChange,
    isClosed,
    canEditFiles,
    canChangeList,
    has,
    add,
    remove,
    switchWhitelist,
    reloadWhitelist,
    send: (command: string) => send(command),
  };
}
