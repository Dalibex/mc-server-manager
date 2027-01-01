import { expect, test } from "vitest";
import { insideOf, listPlayers, matches, withoutHidden } from "./players";

const known = (name: string, lastSeen: number | null = 1) => ({ name, uuid: `id-${name}`, lastSeen });

const online = (name: string, uuid: string | null = null) => ({ name, uuid });

test("puts the connected players first and repeats nobody", () => {
  const players = listPlayers([online("zoe"), online("Ana")], [known("Leo", 9), known("ana", 5), known("Leo", 2)]);
  expect(players.map(({ name, uuid, isOnline }) => [name, uuid, isOnline])).toEqual([
    ["Ana", "id-ana", true],
    ["zoe", null, true],
    ["Leo", "id-Leo", false],
  ]);
});

test("the identifier of a connected player is the one of now", () => {
  const [player] = listPlayers([online("Ana", "new")], [known("Ana")]);
  expect(player).toEqual({ name: "Ana", uuid: "new", lastSeen: 1, isOnline: true });
});

test("skips the players who hide their name", () => {
  expect(withoutHidden(["Anonymous Player", "Ana", "Anonymous Player"])).toEqual(["Ana"]);
});

test("finds a player by a part of the name", () => {
  expect(matches(known("Notch"), " OTC ")).toBe(true);
  expect(matches(known("Notch"), "x")).toBe(false);
  expect(matches(known("Notch"), "")).toBe(true);
});

test("an unknown number of players is not the same as nobody inside", () => {
  const players = (online: number) => ({ online, max: 9, names: [] });
  expect(insideOf(players(0), "")).toBe("nobody");
  expect(insideOf(players(2), "Ana")).toBe("counted");
  expect(insideOf(null, "Ana")).toBe("named");
  expect(insideOf(null, "")).toBe("unknown");
});
