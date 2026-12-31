import {
  launchOptions,
  saveLaunchSettings,
  type LaunchOptions,
  type LaunchSettings,
  type Server,
} from "./api";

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
export const changeLaunchSettings = (
  server: Server,
  change: (newest: LaunchOptions) => Partial<LaunchSettings>,
) =>
  inTurn(server, async () => {
    const newest = await launchOptions(server);
    return saveLaunchSettings(server, { ...newest.settings, ...change(newest) });
  });
