import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

export interface Server {
  name: string;
  path: string;
  runtime: "docker" | "native";
  loader: "vanilla" | "fabric" | "forge" | "neoforge" | "paper" | "unknown";
  minecraftVersion: string | null;
  port: number;
  container: string | null;
  problem: string | null;
}

export const loadSettings = () =>
  invoke<{ serversFolder: string | null }>("load_settings");

export const setServersFolder = (folder: string) =>
  invoke<Server[]>("set_servers_folder", { folder });

export const listServers = (folder: string) =>
  invoke<Server[]>("list_servers", { folder });

export const askFolder = () => open({ directory: true });
