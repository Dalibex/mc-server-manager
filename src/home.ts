import { looksClosed, type Server, type ServerState } from "./api";
import { withoutHidden } from "./players";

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

/** Whether a server has a process, as far as the app knows. Without Docker, for example, nobody knows
 * anything about its servers. */
export const isOn = (state: ServerState | undefined) =>
  state !== undefined && !looksClosed(state) && (state.state !== "unknown" || state.port !== null);

/** How many servers run and how many people play, or whether all of them are off. */
export function summaryOf(states: readonly (ServerState | undefined)[]) {
  const running = states.filter((state) => state?.state === "running");
  return {
    running: running.length,
    playing: running.reduce((sum, state) => sum + (state?.players?.online ?? 0), 0),
    areAllOff: states.every((state) => state?.state === "stopped"),
  };
}

/** The names that a server tells. Several players can hide theirs. */
export const namesOf = (state: ServerState | undefined) => [
  ...new Set(withoutHidden(state?.players?.names ?? [])),
];
