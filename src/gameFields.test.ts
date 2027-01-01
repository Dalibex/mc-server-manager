import { expect, test } from "vitest";
import { EXPLAINED_TEXTS, fieldsOf, isNew, isValid } from "./gameFields";
import { LANGUAGES } from "./languages";

test("shows only the options of the file, and the strange ones at the end", () => {
  const fields = fieldsOf({
    "some-mod-option": "12",
    "new-switch": "false",
    pvp: "true",
    motd: "Hi",
    "rcon.port": "25575",
  });
  expect(fields.map(({ key, group, control, texts }) => [key, group, control.kind, texts])).toEqual([
    ["motd", "basic", "motd", "motd"],
    ["pvp", "basic", "switch", "pvp"],
    ["rcon.port", "network", "number", "rcon-port"],
    ["some-mod-option", "other", "text", null],
    ["new-switch", "other", "switch", null],
  ]);
});

test("a text can be the word of a switch", () => {
  const kinds = fieldsOf({ "level-seed": "true", motd: "false", pvp: "true" });
  expect(kinds.map(({ control }) => control.kind)).toEqual(["motd", "switch", "text"]);
});

test("knows the numbers that old versions use for the difficulty", () => {
  const control = (value: string) => fieldsOf({ difficulty: value })[0].control;
  expect(control("2")).toMatchObject({ kind: "choice", isOld: true });
  expect(control("hard")).toMatchObject({ kind: "choice", isOld: false });
});

test("notices a number that the browser would refuse, also without its box", () => {
  const [players] = fieldsOf({ "max-players": "20" });
  for (const text of ["1", "10000", "1e3"]) expect(isValid(players, text), text).toBe(true);
  for (const text of ["", " ", "0", "10001", "2.5", "many"]) {
    expect(isValid(players, text), text).toBe(false);
  }
  const [seed, time] = fieldsOf({ "max-tick-time": "60000", "level-seed": "" });
  expect([isValid(seed, ""), isValid(time, "-1")]).toEqual([true, true]);
});

test("explains every option in every language", () => {
  for (const { texts: { game } } of Object.values(LANGUAGES)) {
    const texts: Record<string, unknown> = game.options;
    const missing = EXPLAINED_TEXTS.filter((key) => !texts[key] || !texts[`${key}-text`]);
    expect(missing).toEqual([]);
  }
});

test("knows a server that has never started", () => {
  expect(isNew({ "server-port": "25565", motd: "Test" })).toBe(true);
  expect(isNew({})).toBe(true);
  expect(isNew({ "server-port": "25565", "level-name": "world" })).toBe(false);
  // Somebody left it empty, and the game uses its usual name
  expect(isNew({ "level-name": "" })).toBe(false);
});
