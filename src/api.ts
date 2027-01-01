import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Language } from "./languages";

export interface Server {
  name: string;
  path: string;
  runtime: "docker" | "native";
  loader: "vanilla" | "fabric" | "forge" | "neoforge" | "paper" | "unknown";
  minecraftVersion: string | null;
  port: number | null;
  container: string | null;
  service: string | null;
  /** The folder with the world, if the app can reach it. */
  data: string | null;
  problem: string | null;
  /** Who closes the Log4Shell hole, if this version has it: the app, or only its loader. It is unknown
   * when the app does not know the version. */
  log4shell: "none" | "unknown" | "closed" | "open";
}

export type Reason =
  | {
      code:
        | "notResponding"
        | "slowStop"
        | "paused"
        | "hiddenJava"
        | "brokenFile"
        | "dockerMissing"
        | "dockerStopped"
        | "dockerSilent";
    }
  | { code: "other" | "closed"; detail: string };

export type Status =
  | { state: "running" | "starting" }
  | { state: "stopping" | "stopped"; reason: Reason | null }
  | { state: "unknown"; reason: Reason };

export type ServerState = Status & {
  /** Where the server answers now. */
  port: number | null;
  /** How the app can stop it. */
  control: "console" | "rcon" | "docker" | "none";
  players: { online: number; max: number; names: readonly string[] } | null;
  /** Only without Docker. The start is in seconds since 1970, and the processor in thousandths of
   * the whole one. The limit is only for the servers that the app started. */
  usage: {
    memoryMb: number;
    cpuPermille: number | null;
    limitMb: number | null;
    started: number;
  } | null;
  /** How many times the game has been late, in the last 10 minutes and since the start, and the longest
   * of the recent ones. It is null if the app cannot know: it does not read the console all the time,
   * or the server has just opened. */
  delays: { recent: number; longestMs: number; sinceStart: number } | null;
  visits: readonly Visit[];
  /** A running server does not write its world by itself, since a backup or because somebody told it
   * so. It stays after the user has read why. */
  savingIsOff: boolean;
  /** What Docker said when the last action failed. */
  error: string | null;
  /** The backup or the restore in progress. */
  work: { kind: WorkKind; stage: "copying" | "checking" | null; percent: number } | null;
  /** How the last one ended, until the user dismisses it. The time is in seconds. */
  result: { kind: WorkKind; error: WorkError | null; time: number } | null;
  /** The app is about to start it again by itself, unless the user stops it. */
  willStart: boolean;
  /** It closed by itself and the app has started it again, until the user says that they know it.
   * The date is in seconds since 1970, and the lines are the last ones of its console. */
  recovered: { closed: number; times: number; lines: string } | null;
};

/** A player who is inside. */
export interface Visit {
  name: string;
  /** When the app first saw the player, in seconds since 1970. */
  since: number;
  /** The player was already inside, so it can be longer. */
  isAtLeast: boolean;
}

export type WorkKind = "backup" | "automaticBackup" | "restore";

export type WorkError =
  | { code: "diskFull" | "dockerClosed" | "worldChanged" }
  | { code: "cannotSave" | "savingIsOff" | "worldInUse" | "other"; detail: string };

export const isWorkError = (value: unknown): value is WorkError =>
  typeof value === "object" && value !== null && "code" in value;

export interface Backup {
  path: string;
  fileName: string;
  /** In bytes. */
  size: number;
  /** In seconds since 1970. */
  modified: number;
}

export interface BackupSettings {
  /** Minutes with players between two automatic backups. */
  everyMinutes: number | null;
  /** How many automatic backups the app keeps. */
  keep: number;
}

export const isOwnBackup = ({ fileName }: Backup) => fileName.startsWith("mcsm-");

/** The app has read it again in full and has found a world. The copy before a restore is not one of
 * them, because it also keeps what is left of a damaged world. */
export const isCheckedBackup = ({ fileName }: Backup) => /^mcsm-(?:auto|manual)-/.test(fileName);

/** The last backup, better if it is one of the app. The list has the newest one first. */
export const lastBackup = (backups: readonly Backup[]) =>
  backups.find(isOwnBackup) ?? backups[0];

/** Whether the server has no process that the app can see. */
export const looksClosed = (state: ServerState) =>
  state.state === "stopped" ||
  (state.state === "unknown" && state.reason.code === "hiddenJava");

/** Whether a container cannot run now. It can start by itself when Docker opens. */
export const isDockerClosed = (state: ServerState | undefined) =>
  state?.state === "stopped" && state.reason?.code === "dockerStopped";

export interface Java {
  program: string;
  version: string;
  major: number;
}

export interface LaunchSettings {
  /** Its main version, such as 21. */
  java: number | null;
  memoryMb: number | null;
  extraArgs: string;
  backups: BackupSettings;
}

export interface Memory {
  mb: number;
  source: { from: "user" | "app" } | { from: "file"; file: string };
}

export interface LaunchOptions {
  settings: LaunchSettings;
  installed: Java[];
  java: Java | null;
  /** The one that the app uses without the choice of the user. */
  recommendedJava: Java | null;
  neededJava: number | null;
  memory: Memory;
  /** The memory without the choice of the user. */
  defaultMemory: Memory;
  totalMb: number;
  /** The options for Java in the file of the modpack. */
  fileArgs: string;
}

export interface StartRequest {
  port?: number;
  allowLowMemory?: boolean;
  allowHiddenJava?: boolean;
  /** The page tries again a start of the core, and the user has not said anything yet. */
  isRetry?: boolean;
}

/** What the user has to solve before the server can start. */
export type StartProblem =
  | { kind: "alreadyRunning" | "busy" | "maybeRunning" | "noProgram" | "noDocker" | "needsEula" }
  | { kind: "noJava"; needed: number | null }
  | { kind: "worldInUse"; server: string }
  | {
      kind: "portInUse";
      port: number;
      server: string | null;
      control: ServerState["control"];
      freePort: number | null;
    }
  | { kind: "lowMemory"; neededMb: number; freeMb: number }
  | { kind: "unprotected"; reason: string };

/** The main color of the app. `src/style.css` has the values of each one. */
export const ACCENTS = [
  "amethyst",
  "emerald",
  "diamond",
  "lapis",
  "redstone",
  "gold",
  "copper",
  "iron",
  "netherite",
  "cherry",
] as const;
export type Accent = (typeof ACCENTS)[number];

/** What the user chooses for the whole app. */
export interface Preferences {
  /** Whether the app may ask Mojang for the skins of the players. */
  showSkins: boolean;
  theme: "system" | "dark" | "light";
  accent: Accent;
  language: "system" | Language;
  /** The app goes on in the hidden icons after the window closes. */
  stayInTray: boolean;
  /** The app asks GitHub for its new versions. */
  findUpdates: boolean;
  animations: boolean;
  /** The blur and the shadows. */
  effects: boolean;
  /** The page can use the graphics card. It counts from the next time that the app opens. */
  hardwareAcceleration: boolean;
}

/** How the user orders the servers in the side panel. It names each one by its folder, also the ones
 * that are missing now. */
export interface PanelOrder {
  groups: readonly PanelGroup[];
  /** The servers without a group. */
  loose: readonly string[];
}

export interface PanelGroup {
  id: number;
  name: string;
  isClosed: boolean;
  servers: readonly string[];
}

export const loadSettings = () =>
  invoke<Preferences & { serversFolder: string | null; panel: PanelOrder }>("load_settings");

export const savePreferences = (preferences: Preferences) =>
  invoke<void>("save_preferences", { preferences });

export const savePanel = (panel: PanelOrder) => invoke<void>("save_panel", { panel });
export interface ChosenFolder {
  folder: string;
  servers: Server[];
}

/** Asks the user for the folder of the servers. */
export const chooseFolder = () => invoke<ChosenFolder | null>("choose_folder");

/** A folder for the servers that the app can create: in the one of the user, or next to the game. */
export interface FolderOffer {
  place: "home" | "minecraft";
  path: string;
}

/** The recommended one comes first. */
export const serversFolders = () => invoke<FolderOffer[]>("servers_folders");

/** Creates that folder, or uses it if it is already there. */
export const createServersFolder = (place: FolderOffer["place"]) =>
  invoke<ChosenFolder>("create_servers_folder", { place });

/** Looks for the servers in the folder that the user chose. */
export const listServers = () => invoke<Server[]>("list_servers");

/** From the newest one to the oldest one. */
export interface GameVersions {
  releases: readonly string[];
  /** The test versions. */
  snapshots: readonly string[];
}

export type NameProblem =
  | "empty"
  | "tooLong"
  | "letters"
  | "dotAtStart"
  | "dotAtEnd"
  | "markAtEnd"
  | "reserved"
  | "taken";

/** Why a server could not be created. */
export type CreateError =
  | { code: "name"; detail: NameProblem }
  | { code: "cancelled" | "busy" | "diskFull" | "noPermission" | "noFolder" | "blocked" | "markInFolder" }
  | { code: "noAnswer" | "damaged" | "other"; detail: string };

export const isCreateError = (value: unknown): value is CreateError =>
  typeof value === "object" && value !== null && "code" in value;

/** Asks Mojang for the versions of the game. */
export const gameVersions = () => invoke<GameVersions>("game_versions");

/** What the app proposes for a new server. */
export interface Proposal {
  memoryMb: number;
  totalMb: number;
  /** The first one that nobody has. */
  port: number | null;
}

export const proposeServer = () => invoke<Proposal>("propose_server");

/** Returns where a new server with that name goes. The error says why it cannot have it. */
export const checkServerName = (name: string) => invoke<string>("check_server_name", { name });

/** Linux keeps the first ports for the system. */
export type PortUser = { kind: "nobody" | "program" | "system" } | { kind: "server"; name: string };

export const portUser = (port: number) => invoke<PortUser>("port_user", { port });

export interface NewServerPlan {
  name: string;
  version: string;
  memoryMb: number;
  port: number;
  acceptsEula: boolean;
}

/** How much of the game has arrived, in bytes. */
export interface Arrived {
  done: number;
  size: number;
}

/** Creates a server in the folder of servers, and returns its path. */
export function createServer(plan: NewServerPlan, onProgress: (arrived: Arrived) => void) {
  const progress = new Channel<Arrived>(onProgress);
  return invoke<string>("create_server", { plan, progress });
}

/** Returns whether there was something to cancel, because it can arrive before `createServer` begins.
 * That one ends some moments later, with an error that says that it is cancelled. */
export const cancelCreation = () => invoke<boolean>("cancel_creation");

const pathOf = (server: Server) => server.path;

/** Returns one state for each server, in the same order. */
export const serverStates = (servers: Server[]) =>
  invoke<ServerState[]>("server_states", { servers: servers.map(pathOf) });

export const launchOptions = (server: Server) =>
  invoke<LaunchOptions>("launch_options", { server: server.path });

/** The settings that are not in `changes` stay as they are. */
export const saveLaunchSettings = (server: Server, changes: Partial<LaunchSettings>) =>
  invoke<LaunchOptions>("save_launch_settings", { server: server.path, changes });

/** What a task does. */
export type TaskAction =
  | {
      kind: "restart";
      /** How long before it the app tells the players. With zero, it does not. */
      warnMinutes: number;
      waitsForPlayers: boolean;
    }
  | { kind: "message"; text: string }
  | { kind: "command"; command: string };

export type Task = {
  /** The core gives one to a new task, which has an empty one. */
  id: string;
  isOn: boolean;
  /** From Monday, which is 1, to Sunday, which is 7. */
  days: number[];
  /** In the clock of the computer. */
  hour: number;
  minute: number;
} & TaskAction;

/** Why a task was not done, or that it was. */
export type TaskOutcome =
  | {
      code:
        | "done"
        | "appClosed"
        | "asleep"
        | "serverOff"
        | "players"
        | "hiddenPlayers"
        | "busy"
        | "stopped"
        | "needsAnswer"
        | "cannotStart"
        | "unreadable";
    }
  | { code: "failed"; detail: string };

/** A task and how it goes. The times are in seconds since 1970. */
export type TaskState = Task & {
  /** The last time. */
  last: { time: number; outcome: TaskOutcome } | null;
  now: { state: "waiting"; until: number } | { state: "running" } | null;
};

export interface StartAgain {
  isOn: boolean;
  /** How many times in a row. */
  times: number;
}

export interface ServerTasks {
  tasks: TaskState[];
  /** How many tasks only another version of the app understands. */
  unknown: number;
  /** Whether the app starts the server again when it closes by itself. */
  startAgain: StartAgain;
  /** It closed too many times in a row, so the app has stopped trying. */
  hasGivenUp: boolean;
  backups: BackupSettings;
}

export const serverTasks = (server: Server) =>
  invoke<ServerTasks>("server_tasks", { server: server.path });

/** Adds a task if its `id` is empty, or changes the one that has it. */
export const saveTask = (server: Server, task: Task) =>
  invoke<ServerTasks>("save_task", { server: server.path, task });

export const deleteTask = (server: Server, id: string) =>
  invoke<ServerTasks>("delete_task", { server: server.path, id });

export const saveStartAgain = (server: Server, startAgain: StartAgain) =>
  invoke<ServerTasks>("save_start_again", { server: server.path, startAgain });

export interface JavaRelease {
  version: string;
  /** In bytes. */
  size: number;
}

/** Asks the Adoptium project for a Java that is enough for a server. */
export const findJava = (needed: number | null) =>
  invoke<JavaRelease | null>("find_java", { needed });

/** Downloads that Java to the folder of the app, and tells how many bytes have arrived. */
export function installJava(needed: number | null, onProgress: (bytes: number) => void) {
  const progress = new Channel<number>(onProgress);
  return invoke<void>("install_java", { needed, progress });
}

export const acceptEula = (server: Server) => invoke<void>("accept_eula", { server: server.path });

/** Returns what the user has to solve first, or nothing if the server starts. */
export const startServer = (server: Server, servers: Server[], request: StartRequest) =>
  invoke<StartProblem | null>("start_server", { server: server.path, servers: servers.map(pathOf), request });

export const stopServer = (server: Server) => invoke<void>("stop_server", { server: server.path });

export interface ConsoleLines {
  /** With a different number, the lines replace the earlier ones. */
  id: number;
  lines: string[];
  /** The number to ask with the next time. */
  next: number;
}

/** Returns the new lines of the console, after the ones that the interface has. */
export const consoleLines = (server: Server, id: number, number: number) =>
  invoke<ConsoleLines>("console_lines", { server: server.path, id, number });

/** Sends a command of the game. Returns its answer, or null if it arrives in the console. */
export const sendCommand = (server: Server, command: string) =>
  invoke<string | null>("send_command", { server: server.path, command });

/** The options of `server.properties`. Each version of the game has its own ones. */
export type GameOptions = Partial<Record<string, string>>;

export const gameOptions = (server: Server) => invoke<GameOptions>("game_options", { server: server.path });

export const changeGameOptions = (server: Server, changes: GameOptions) =>
  invoke<void>("change_game_options", { server: server.path, changes });

/** Why the app cannot change an option of a Compose file: a variable has its value, another file can
 * have it, the file writes it in a way that the app does not change, or another option decides. */
export type Obstacle =
  | { code: "variable" | "elsewhere" | "shape" }
  | { code: "overruled"; detail: string };

/** An option of a Compose file. Without a value, the file does not have it, or the obstacle says where
 * the value is. */
export interface ComposeOption {
  value: string | null;
  obstacle: Obstacle | null;
}

export interface ComposeOptions {
  /** Tells one text of the file from another. A change needs the last one. */
  stamp: string;
  kind: ComposeOption;
  version: ComposeOption;
  options: Readonly<Partial<Record<string, ComposeOption>>>;
}

export const composeOptions = (server: Server) =>
  invoke<ComposeOptions>("compose_options", { server: server.path });

export const changeComposeOptions = (server: Server, stamp: string, changes: GameOptions) =>
  invoke<void>("change_compose_options", { server: server.path, stamp, changes });

export interface PlayerLists {
  whitelist: string[];
  operators: string[];
  banned: string[];
}

export const playerLists = (server: Server) => invoke<PlayerLists>("player_lists", { server: server.path });

/** Only for a closed server without Docker. It can ask Mojang who the player is. */
export const addToWhitelist = (server: Server, name: string) =>
  invoke<void>("add_to_whitelist", { server: server.path, name });

/** Only for a closed server without Docker. */
export const removeFromWhitelist = (server: Server, name: string) =>
  invoke<void>("remove_from_whitelist", { server: server.path, name });

export interface KnownPlayer {
  name: string;
  uuid: string | null;
  /** In seconds since 1970. Without it, the player has not joined this world. */
  lastSeen: number | null;
}

/** The players that the server remembers, with the last one to leave first. */
export const knownPlayers = (server: Server) =>
  invoke<KnownPlayer[]>("known_players", { server: server.path });

export interface PlayerTime {
  /** The server forgets it one month after its last use. */
  name: string | null;
  uuid: string;
  /** In seconds. */
  played: number;
  /** The same as in `KnownPlayer`. */
  lastSeen: number | null;
}

/** How long each player has played in the world of a server, with the longest time first. */
export const playerTimes = (server: Server) =>
  invoke<PlayerTime[]>("player_times", { server: server.path });

/** What the app knows about one hour. An hour that it did not measure is not in the list. */
export interface PlayHour {
  /** Its number since 1970, in UTC. */
  hour: number;
  /** How many of its minutes the app measured. */
  minutes: number;
  /** The players of those minutes, added up. */
  playerMinutes: number;
}

/** How many players a server had in each hour of the last four weeks. */
export const playHours = (server: Server) =>
  invoke<PlayHour[]>("play_hours", { server: server.path });

/** Asks the server who is connected, also the players who hide their name in the server list. It is
 * null if the app cannot ask without writing in the console of the server. */
export const onlinePlayers = (server: Server) =>
  invoke<KnownPlayer[] | null>("online_players", { server: server.path });

/** The PNG file of a skin, which is empty if the player has none. */
export const playerSkin = (name: string, uuid: string | null) =>
  invoke<ArrayBuffer>("player_skin", { name, uuid });

/** The PNG file of the picture of a server, which is empty if it has none. The game shows the one of
 * the world when the server has none. */
export const serverIcon = (server: Server, place: "server" | "world") =>
  invoke<ArrayBuffer>("server_icon", { server: server.path, place });

/** The PNG file must have 64 by 64 pixels. */
export const saveServerIcon = (server: Server, icon: Uint8Array) =>
  invoke<void>("save_server_icon", { server: server.path, icon: Array.from(icon) });

export const removeServerIcon = (server: Server) =>
  invoke<void>("remove_server_icon", { server: server.path });

/** The items of the Minecraft on this computer. `readGameItems` explains the answer. */
export const gameItems = (language: string) => invoke<ArrayBuffer>("game_items", { language });

/** The PNG file of the stone of a main color, or nothing without the game. */
export const gameStone = (stone: Accent) => invoke<ArrayBuffer>("game_stone", { stone });

/** The PNG file of the banner of a server, which is empty if the user has not chosen any. */
export const serverBanner = (server: Server) =>
  invoke<ArrayBuffer>("server_banner", { server: server.path });

/** The PNG file must have the size of `BANNER`. */
export const saveServerBanner = (server: Server, banner: Uint8Array) =>
  invoke<void>("save_server_banner", { server: server.path, banner: Array.from(banner) });

export const removeServerBanner = (server: Server) =>
  invoke<void>("remove_server_banner", { server: server.path });

/** The names of the landscapes of the Minecraft on this computer, the newest ones first. */
export const gameViews = () => invoke<string[]>("game_views");

/** The PNG file of a landscape, which is empty if it is not there any more. */
export const gameView = (name: string) => invoke<ArrayBuffer>("game_view", { name });

/** Opens `server.properties` in the text editor of the system. */
export const openGameOptions = (server: Server) =>
  invoke<void>("open_game_options", { server: server.path });

/** Opens the Compose file in the text editor of the system. */
export const openComposeFile = (server: Server) =>
  invoke<void>("open_compose_file", { server: server.path });

/** In seconds. The last two are since 1970. */
export interface WorldTimes {
  /** How long the world has run. */
  total: number;
  /** When the game wrote that total. */
  saved: number | null;
  /** When the server wrote its last line. */
  lastLine: number | null;
}
/** It is null when the server has no world yet. */
export const worldTimes = (server: Server) =>
  invoke<WorldTimes | null>("world_times", { server: server.path });

export interface ModProblem {
  name: string;
  /** What that mod needs, or cannot work with. */
  other: string;
  /** `platform` is for the version of the game or of its loader. */
  kind: "missing" | "wrongVersion" | "platform" | "conflict";
}

/** The file is null if it is not in `mods`. */
export interface FailedMod {
  name: string;
  file: string | null;
}

export type CrashCause =
  | {
      kind:
        | "outOfMemory"
        | "portInUse"
        | "wrongAddress"
        | "portDenied"
        | "damagedWorld"
        | "worldInUse";
    }
  /** A Java of 32 bits says the same when the computer has enough memory. */
  | { kind: "noFreeMemory"; mayNeed64Bits: boolean }
  /** Without `isSure` it is a guess. A `clientMod` used a part of the game that a server does not
   * have, and the app may not know which mod it is. */
  | { kind: "mods" | "clientMod"; mods: FailedMod[]; isSure: boolean }
  | { kind: "duplicateMod"; name: string; files: string[] }
  | { kind: "incompatibleMods"; problems: ModProblem[] }
  | { kind: "oldJava" | "newJava"; needed: number | null }
  | { kind: "slowTick"; seconds: number | null }
  /** The description is the one of the server. */
  | { kind: "unknown"; description: string | null };

export interface CrashReport {
  cause: CrashCause;
  /** In seconds since 1970. */
  closed: number;
  /** How many seconds it was open. */
  ran: number;
  /** When the game last wrote the world, in seconds since 1970. */
  saved: number | null;
  mayHaveLostChanges: boolean;
  /** For somebody who can help, without what is private. */
  text: string;
}

/** Why a server closed by itself. It is null if it did not, or if the user has opened it again. */
export const crashReport = (server: Server) =>
  invoke<CrashReport | null>("crash_report", { server: server.path });

/** Opens the folder `mods` of the server in the file manager of the system. */
export const openMods = (server: Server) => invoke<void>("open_mods", { server: server.path });

/** Opens the folder of the server in the file manager of the system. */
export const openFolder = (server: Server) =>
  invoke<void>("open_folder", { server: server.path });

/** Opens a page in the browser of the user. The core knows its address. */
export const openLink = (link: "hamachi" | "author") => invoke<void>("open_link", { link });

/** Opens the page of the router, the one of the first network in the invitation. */
export const openRouter = (server: Server) =>
  invoke<void>("open_router", { server: server.path });

/** What goes to the trash with a server. */
export interface Removal {
  bytes: number;
  backups: number;
  /** The trash can take it. */
  fits: boolean;
  /** Its world is not in its folder, and stays where it is. */
  keepsWorld: boolean;
}

export const serverRemoval = (server: Server) =>
  invoke<Removal>("server_removal", { server: server.path });

/** Sends a closed server to the trash of the system. The core checks the name too. */
export const removeServer = (server: Server, name: string) =>
  invoke<void>("remove_server", { server: server.path, name });

/** The addresses of this computer for the people who want to join a server. */
export interface Invitation {
  /** The networks of this computer that have a router. The first one is the way to the internet. The
   * `address` has the port when the game needs it, and the `computer` never has it. */
  homes: { name: string; address: string; computer: string; router: string }[];
  hamachi: string | null;
  /** The way to the internet leaves by an adapter that a program made. */
  vpn: boolean;
  port: number | null;
  /** Who can reach the server, because of the address where it listens. */
  reach: "everyone" | "onlyHere" | "home" | "hamachi" | "outside" | "other" | "unknown";
  /** The only address where it accepts players, if there is only one. */
  only: string | null;
}
export const invitation = (server: Server) =>
  invoke<Invitation>("invitation", { server: server.path });

export interface Outside {
  /** `another` is a server with another version, and `unsure` one that may be this one or not. With `unchecked`, a service failed, and nobody knows whether the server answers. */
  result:
    | "answers"
    | "another"
    | "unsure"
    | "silent"
    | "hidden"
    | "unchecked"
    | "noInternet";
  address: string | null;
  /** Only the people who have IPv6 too can use that address. */
  ipv6: boolean;
}
/** Asks services on the internet whether a running server answers from outside. They receive the
 * public address of this computer. */
export const checkFromOutside = (server: Server) =>
  invoke<Outside>("check_from_outside", { server: server.path });

/** What a container uses. Docker needs one or two seconds to measure it. */
export const dockerUsage = (server: Server) =>
  invoke<{
    memoryMb: number | null;
    memoryLimitMb: number | null;
    cpuPermille: number | null;
    started: string;
  }>("docker_usage", { server: server.path });

export interface UsagePoint {
  /** In seconds since 1970. */
  time: number;
  memoryMb: number | null;
  /** Thousandths of the whole processor. */
  cpuPermille: number | null;
}

export interface UsageSummary {
  average: number;
  highest: number;
}

export interface UsageHistory {
  /** The end of the chart, in seconds since 1970. */
  now: number;
  /** The seconds between two points. After a much longer time, nobody was measuring. */
  step: number;
  points: UsagePoint[];
  memory: UsageSummary | null;
  cpu: UsageSummary | null;
}

/** What a server used in the last minutes, also before the app opened. */
export const usageHistory = (server: Server, minutes: number) =>
  invoke<UsageHistory>("usage_history", { server: server.path, minutes });

export const listBackups = (server: Server) => invoke<Backup[]>("list_backups", { server: server.path });

/** Starts a backup. The state of the server tells how it continues. */
export const backUp = (server: Server) => invoke<void>("back_up", { server: server.path });

/** Starts to replace the world with the one of a backup. */
export const restoreBackup = (server: Server, fileName: string) =>
  invoke<void>("restore_backup", { server: server.path, fileName });

export const deleteBackup = (server: Server, fileName: string) =>
  invoke<void>("delete_backup", { server: server.path, fileName });

export const forgetResult = (server: Server) => invoke<void>("forget_result", { server: server.path });

/** The user knows that the app has started the server again. */
export const forgetRecovery = (server: Server) =>
  invoke<void>("forget_recovery", { server: server.path });

/** Ends the process without saving the world. */
export const killServer = (server: Server) => invoke<void>("kill_server", { server: server.path });

/** Saves and closes the servers of the app, and then closes the app. */
export const stopAndExit = () => invoke<void>("stop_and_exit");

/** Closes the window and leaves the icon. With `stays`, the app goes on also without servers. */
export const keepInBackground = (stays: boolean) => invoke<void>("keep_in_background", { stays });

/** The app was closing, but something failed, and the user has to read it. */
export const onClosingCancelled = (react: () => void) => listen("closing-cancelled", react);

/** Tells the app that the page works. Without it, the app closes the window by itself. */
export const closingQuestionIsOpen = () => invoke<void>("closing_question_is_open");

/** The texts of the hidden icon, for when there is no window. `TrayTexts` in
 * `src-tauri/src/tray.rs` has the same names. */
export const TRAY_TEXTS = [
  "serverIsOn",
  "open",
  "stopAndQuit",
  "quit",
  "shutdown",
  "start",
  "save",
  "backUp",
  "stop",
  "cancel",
  "running",
  "starting",
  "stopping",
  "stopped",
  "unknown",
  "openedOutside",
  "backingUp",
  "restoring",
  "backedUp",
  "backupFailed",
  "restoreFailed",
  "saved",
  "failed",
  "closedAlone",
  "dockerFailed",
  "askStop",
  "askQuit",
  "askQuitRestarting",
  "askQuitCreating",
  "askQuitUnsaved",
  "restartIn",
  "restartInOne",
  "restartWaits",
] as const;
export type TrayTexts = Record<(typeof TRAY_TEXTS)[number], string> & {
  /** The text of each code of an error. */
  errors: Record<string, string>;
};
export const setTrayTexts = (texts: TrayTexts) => invoke<void>("set_tray_texts", { texts });

/** The path of a server, and how it was running if the app had closed it. */
export interface WantedStart {
  server: string;
  request: StartRequest;
}
/** The next server that needs an answer here to start: the user wanted it from the hidden icon, or
 * the app had to start it by itself. */
export const takeWantedStart = () => invoke<WantedStart | null>("take_wanted_start");
/** The same, when the window was already open. */
export const onStartWanted = (look: () => void) => listen("start-wanted", look);

/** What the page has that is not in the core: changes without saving, an error or a question for the
 * user, or some work, such as a server that is about to start again. With any of them, closing the
 * window only hides it. */
export const keepPage = (page: {
  hasDrafts: boolean;
  hasProblem: boolean;
  isWorking: boolean;
  isRestarting: boolean;
}) => invoke<void>("keep_page", page);
/** The app wants to know that the page works before it hides the window. */
export const onPageCheck = (answer: () => void) => listen("page-check", answer);
/** Opens the hidden window, because the page has something to say. */
export const showWindow = () => invoke<void>("show_window");

export interface UpdateStatus {
  /** The version of this app. */
  current: string;
  /** The new version that is ready to install. */
  next: string | null;
  isInstalling: boolean;
  /** Why the last try failed, also when the app tried alone. */
  failure: string | null;
}
export const updateStatus = () => invoke<UpdateStatus>("update_status");
export const onUpdateChange = (look: () => void) => listen("update-changed", look);
/** The app closes, and opens again with the new version. It only returns with an error. */
export const installUpdate = () => invoke<void>("install_update");

/** What ends when the app closes: servers, or only the automatic backups of others. With `tray`,
 * nothing ends, but the user does not know yet where the app goes. */
export type ClosingQuestion = "servers" | "backups" | "tray" | "unsaved";

export const onAskBeforeClosing = (ask: (question: ClosingQuestion) => void) =>
  listen<ClosingQuestion>("ask-before-closing", (event) => ask(event.payload));

