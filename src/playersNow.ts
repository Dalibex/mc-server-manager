import type { ServerState, Visit } from "./api";
import type { OnlinePlayer } from "./players";

export interface PlayerNow extends OnlinePlayer {
  /** It is null for a moment, until the core knows about the player. */
  visit: Visit | null;
}

/** Who is inside a server, for its summary. */
export interface Inside {
  /** The ones whose name the app knows, with the first one to come first. So nobody moves when
   * somebody joins. */
  players: readonly PlayerNow[];
  /** How many there are, if the server tells it. */
  count: number | null;
  max: number | null;
  /** When the server told it, in milliseconds. */
  told: number | null;
}

interface Found {
  state: ServerState | undefined;
  online: readonly OnlinePlayer[];
  count: number | null;
}

/** A server that does not answer two checks in a row still counts as running. */
const PATIENCE = 10_000;

/** `before` is the last answer of this function. Nobody has left because one check got no answer. */
export function insideNow(
  before: Inside | undefined,
  { state, online, count }: Found,
  now: number,
): Inside {
  const told = state?.players ?? null;
  if (!told && before?.told && now - before.told < PATIENCE) return before;
  const visits = new Map(state?.visits.map((visit) => [visit.name, visit]));
  const names = new Map(online.map((player) => [player.name, player]));
  // With more than 12 players, the game only tells some names, and different ones each time. Without
  // any name, nobody knows who has left.
  if (told?.names.length && count !== null && told.names.length < count) {
    for (const name of visits.keys()) {
      if (names.size < count && !names.has(name)) names.set(name, { name, uuid: null });
    }
  }
  const since = ({ visit }: PlayerNow) => visit?.since ?? Infinity;
  // Some servers write other things in the place of the names
  const players = (count === 0 ? [] : [...names.values()])
    .map((player) => ({ ...player, visit: visits.get(player.name) ?? null }))
    .sort((one, other) =>
      since(one) === since(other) ? one.name.localeCompare(other.name) : since(one) - since(other),
    );
  return { players, count, max: told?.max ?? null, told: told && now };
}
