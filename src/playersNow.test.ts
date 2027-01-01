import { expect, test } from "vitest";
import type { ServerState } from "./api";
import { insideNow, type Inside } from "./playersNow";

const visit = (name: string, since: number) => ({ name, since, isAtLeast: false });
const player = (name: string) => ({ name, uuid: null });

function look(
  names: string[],
  online: number,
  visits: ServerState["visits"],
  before?: Inside,
  now = 1000,
) {
  const state = { players: { online, max: 20, names }, visits } as Partial<ServerState> as ServerState;
  return insideNow(before, { state, online: names.map(player), count: online }, now);
}
const namesOf = ({ players }: Inside) => players.map(({ name }) => name);

test("the first one to come goes first, in any order of the names", () => {
  const visits = [visit("Ana", 30), visit("Bob", 10), visit("Leo", 30)];
  const inside = look(["Leo", "Ana", "Bob", "Zoe"], 4, visits);
  // The core knows about the last one in the next check
  expect(namesOf(inside)).toEqual(["Bob", "Ana", "Leo", "Zoe"]);
  expect(inside.players[0].visit?.since).toBe(10);
  expect(inside.players[3].visit).toBeNull();
  expect([inside.count, inside.max]).toEqual([4, 20]);
});

test("a name twice is one player, and a message in the place of the names is nobody", () => {
  expect(namesOf(look(["Ana", "Ana"], 2, []))).toEqual(["Ana"]);
  expect(namesOf(look(["Welcome to my server"], 0, []))).toEqual([]);
});

test("the players stay while a check gets no answer, and not for ever", () => {
  const visits = [visit("Ana", 10)];
  const before = look(["Ana"], 1, visits, undefined, 1000);
  const state = { players: null, visits } as Partial<ServerState> as ServerState;
  const silent = { state, online: [], count: null };
  expect(insideNow(before, silent, 5000)).toBe(before);
  const later = insideNow(before, silent, 11_000);
  expect([namesOf(later), later.count, later.told]).toEqual([[], null, null]);
  // A server that never tells it has nothing to wait for
  const answer = { ...silent, online: [player("Leo")], count: 1 };
  expect(namesOf(insideNow(later, answer, 11_500))).toEqual(["Leo"]);
});

test("an answer that does not tell the players is not an empty server", () => {
  const state = { players: null, visits: [visit("Ana", 10)] } as Partial<ServerState> as ServerState;
  const inside = insideNow(undefined, { state, online: [], count: null }, 1000);
  expect([namesOf(inside), inside.count]).toEqual([[], null]);
});

test("shows no name from before when the server tells how many there are and not who", () => {
  // The core drops the names if a plugin writes other things there
  expect(namesOf(look([], 2, [visit("Ana", 10), visit("Leo", 20)]))).toEqual([]);
});

test("does not change the names all the time when the game only tells some of them", () => {
  const visits = [visit("Ana", 1), visit("Bob", 2), visit("Leo", 3), visit("Old", 4)];
  expect(namesOf(look(["Leo", "Ana"], 3, visits))).toEqual(["Ana", "Bob", "Leo"]);
  expect(namesOf(look(["Bob", "Leo"], 3, visits))).toEqual(["Ana", "Bob", "Leo"]);
  // The one who is left is somebody who hides the name, and not the one who has gone
  const state = {
    players: { online: 2, max: 20, names: ["Ana", "Anonymous Player"] },
    visits,
  } as Partial<ServerState> as ServerState;
  const inside = insideNow(undefined, { state, online: [player("Ana")], count: 2 }, 0);
  expect(namesOf(inside)).toEqual(["Ana"]);
});
