import { invoke } from "@tauri-apps/api/core";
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
        | "paused"
        | "hiddenJava"
        | "brokenFile"
        | "dockerMissing"
        | "dockerStopped"
        | "dockerSilent";
    }
  | { code: "other"; detail: string };

export type Status =
  | { state: "running" | "starting" }
  | { state: "stopped"; reason: Reason | null }
  | { state: "unknown"; reason: Reason };

export const loadSettings = () =>
  invoke<{ serversFolder: string | null }>("load_settings");

export const setServersFolder = (folder: string) =>
  invoke<Server[]>("set_servers_folder", { folder });

export const listServers = (folder: string) =>
  invoke<Server[]>("list_servers", { folder });

/** Returns one status for each server, in the same order. */
export const serverStatuses = (servers: Server[]) =>
  invoke<Status[]>("server_statuses", { servers });

export const askFolder = () => open({ directory: true });
