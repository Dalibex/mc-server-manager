import type { KnownPlayer, ServerState } from "./api";

export interface ListedPlayer extends KnownPlayer {
  isOnline: boolean;
}

const key = (name: string) => name.toLowerCase();

export type OnlinePlayer = Pick<KnownPlayer, "name" | "uuid">;

/** The game writes this instead of the name of a player who turned off "Allow Server Listings". */
const HIDDEN_NAME = "Anonymous Player";
export const withoutHidden = (names: readonly string[]) =>
  names.filter((name) => name !== HIDDEN_NAME);

/** The connected players, and the ones that the server remembers, without repeating them. */
export function listPlayers(
  online: readonly OnlinePlayer[],
  known: readonly KnownPlayer[],
): ListedPlayer[] {
  // A player who changes between a real account and an offline one has two entries
  const byName = new Map<string, KnownPlayer>();
  for (const player of known) if (!byName.has(key(player.name))) byName.set(key(player.name), player);
  const now = new Map(online.map((player) => [key(player.name), player]));
  const connected = [...now.values()]
    .sort((one, other) => one.name.localeCompare(other.name))
    .map(({ name, uuid }) => {
      const before = byName.get(key(name));
      return {
        name,
        uuid: uuid ?? before?.uuid ?? null,
        lastSeen: before?.lastSeen ?? null,
        isOnline: true,
      };
    });
  const rest = [...byName.values()].filter(({ name }) => !now.has(key(name)));
  return [...connected, ...rest.map((player) => ({ ...player, isOnline: false }))];
}

export const matches = (player: KnownPlayer, search: string) =>
  key(player.name).includes(key(search.trim()));

/** What the app can say about who is inside before it closes a server. Without a number, some names
 * can still be there, and no names does not mean nobody. */
export function insideOf(players: ServerState["players"], names: string) {
  if (players) return players.online ? "counted" : "nobody";
  return names ? "named" : "unknown";
}
