import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";

export interface Server {
  name: string;
  path: string;
  runtime: "docker" | "native";
  loader: "vanilla" | "fabric" | "forge" | "neoforge" | "paper" | "unknown";
  minecraftVersion: string | null;
  port: number | null;
  container: string | null;
  service: string | null;
  problem: string | null;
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
  /** What Docker said when the last action failed. */
  error: string | null;
};

/** Whether the server has no process that the app can see. */
export const looksClosed = (state: ServerState) =>
  state.state === "stopped" ||
  (state.state === "unknown" && state.reason.code === "hiddenJava");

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
}

export interface Memory {
  mb: number;
  source: { from: "user" | "app" } | { from: "file"; file: string };
}

export interface LaunchOptions {
  settings: LaunchSettings;
  installed: Java[];
  java: Java | null;
  neededJava: number | null;
  memory: Memory;
  /** The memory without the choice of the user. */
  defaultMemory: Memory;
  totalMb: number;
}

export interface StartRequest {
  port?: number;
  allowLowMemory?: boolean;
  allowHiddenJava?: boolean;
}

/** What the user has to solve before the server can start. */
export type StartProblem =
  | { kind: "alreadyRunning" | "maybeRunning" | "noProgram" | "noDocker" | "needsEula" }
  | { kind: "noJava"; needed: number | null }
  | {
      kind: "portInUse";
      port: number;
      server: string | null;
      control: ServerState["control"];
      freePort: number | null;
    }
  | { kind: "lowMemory"; neededMb: number; freeMb: number };

export const loadSettings = () =>
  invoke<{ serversFolder: string | null }>("load_settings");

export const setServersFolder = (folder: string) =>
  invoke<Server[]>("set_servers_folder", { folder });

export const listServers = (folder: string) =>
  invoke<Server[]>("list_servers", { folder });

/** Returns one state for each server, in the same order. */
export const serverStates = (servers: Server[]) =>
  invoke<ServerState[]>("server_states", { servers });

export const launchOptions = (server: Server) =>
  invoke<LaunchOptions>("launch_options", { server });

export const saveLaunchSettings = (server: Server, settings: LaunchSettings) =>
  invoke<LaunchOptions>("save_launch_settings", { server, settings });

export const acceptEula = (server: Server) => invoke<void>("accept_eula", { server });

/** Returns what the user has to solve first, or nothing if the server starts. */
export const startServer = (server: Server, servers: Server[], request: StartRequest) =>
  invoke<StartProblem | null>("start_server", { server, servers, request });

export const stopServer = (server: Server) => invoke<void>("stop_server", { server });

export interface ConsoleLines {
  /** With a different number, the lines replace the earlier ones. */
  id: number;
  lines: string[];
  /** The number to ask with the next time. */
  next: number;
}

/** Returns the new lines of the console, after the ones that the interface has. */
export const consoleLines = (server: Server, id: number, number: number) =>
  invoke<ConsoleLines>("console_lines", { server, id, number });

/** Sends a command of the game. The answer arrives in the console. */
export const sendCommand = (server: Server, command: string) =>
  invoke<void>("send_command", { server, command });

/** Ends the process without saving the world. */
export const killServer = (server: Server) => invoke<void>("kill_server", { server });

/** Saves and closes the servers of the app, and then closes the app. */
export const stopAndExit = () => invoke<void>("stop_and_exit");

export const keepInBackground = (texts: { tooltip: string; open: string; quit: string }) =>
  invoke<void>("keep_in_background", { texts });

export const onAskBeforeClosing = (ask: () => void) => listen("ask-before-closing", ask);

export const askFolder = () => open({ directory: true });
