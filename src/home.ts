import type { Server, ServerState } from "./api";

/** What the start of the app shows about a server. */
export interface HomeServer {
  server: Server;
  state: ServerState | undefined;
  /** What went wrong, for the user to look at its page. */
  warning: string | null;
  /** What the app is doing with it, or why nobody knows its state. */
  note: string | null;
}

export type Action = "start" | "stop" | "restart" | "kill";
