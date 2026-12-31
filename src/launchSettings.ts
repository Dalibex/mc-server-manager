import { shallowReactive } from "vue";
import {
  launchOptions,
  saveLaunchSettings,
  type LaunchOptions,
  type LaunchSettings,
  type Server,
} from "./api";

/** The parts of the window that change these settings. */
type Part = "start" | "backups";
/** Why the last save of each part failed. It stays when the user goes to another part. */
const failures = shallowReactive(new Map<string, unknown>());
export const saveFailure = ({ path }: Server, part: Part) => failures.get(`${part} ${path}`);

/** The last thing that each server waits for, by its path. */
const turns = new Map<string, Promise<unknown>>();

function inTurn<T>({ path }: Server, action: () => Promise<T>): Promise<T> {
  const turn = (turns.get(path) ?? Promise.resolve()).then(action);
  turns.set(
    path,
    turn.catch(() => undefined),
  );
  return turn;
}

/** Waits for the saves on their way, so that the answer is never older than one of them. */
export const readLaunchOptions = (server: Server) => inTurn(server, () => launchOptions(server));

/** Several parts of the window change these settings, and a save sends all of them. So each one waits
 * for the one before, and changes only its own fields over the newest ones. */
export function changeLaunchSettings(
  server: Server,
  change: (newest: LaunchOptions) => Partial<LaunchSettings>,
  part: Part = "start",
) {
  const key = `${part} ${server.path}`;
  failures.delete(key);
  return inTurn(server, async () => {
    try {
      const newest = await launchOptions(server);
      return await saveLaunchSettings(server, { ...newest.settings, ...change(newest) });
    } catch (reason) {
      failures.set(key, reason);
      throw reason;
    }
  });
}
