import type { ServerState } from "./api";

/** The name of the text of each one. */
export type Warning =
  | "warning.action"
  | "warning.docker"
  | "warning.recovered"
  | "warning.savingIsOff"
  | "tray.closedAlone"
  | "tray.backupFailed"
  | "tray.restoreFailed";

/** What went wrong in a server. The list of servers shows it, because the page of that server can be
 * out of sight. */
export function warningsOf(state: ServerState | undefined, hasFailed: boolean): Warning[] {
  const found: Warning[] = [];
  if (hasFailed) found.push("warning.action");
  if (!state) return found;
  if (state.error !== null) found.push("warning.docker");
  if (state.state === "stopped" && state.reason?.code === "closed") found.push("tray.closedAlone");
  if (state.recovered) found.push("warning.recovered");
  const { result } = state;
  // That backup can be good
  if (result?.error?.code === "savingIsOff") found.push("warning.savingIsOff");
  else if (result?.error) {
    found.push(result.kind === "restore" ? "tray.restoreFailed" : "tray.backupFailed");
  }
  return found;
}
