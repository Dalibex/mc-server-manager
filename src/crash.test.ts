import { expect, test } from "vitest";
import type { CrashCause, ModProblem } from "./api";
import { crashTextsOf } from "./crash";
import { LANGUAGES } from "./languages";

const create = { name: "Create", file: "create.jar" };
const foo = { name: "Foo", file: null };
const mods = (isSure: boolean, ...list: (typeof create | typeof foo)[]): CrashCause => ({
  kind: "mods",
  mods: list,
  isSure,
});

const clientMod = (isSure: boolean, ...list: (typeof create)[]): CrashCause => ({
  kind: "clientMod",
  mods: list,
  isSure,
});
const incompatible = (...kinds: ModProblem["kind"][]): CrashCause => ({
  kind: "incompatibleMods",
  problems: kinds.map((kind) => ({ name: "Create", other: "Flywheel", kind })),
});

const causes: CrashCause[] = [
  { kind: "noFreeMemory", mayNeed64Bits: true },
  { kind: "noFreeMemory", mayNeed64Bits: false },
  { kind: "newJava", needed: 17 },
  { kind: "newJava", needed: null },
  { kind: "wrongAddress" },
  { kind: "portDenied" },
  { kind: "worldInUse" },
  clientMod(true, create),
  clientMod(false, create),
  clientMod(false),
  { kind: "duplicateMod", name: "create", files: ["a.jar", "b.jar"] },
  incompatible("missing", "wrongVersion", "conflict"),
  incompatible("platform"),
  incompatible("platform", "missing"),
  { kind: "outOfMemory" },
  { kind: "portInUse" },
  { kind: "damagedWorld" },
  mods(true, create),
  mods(false, create),
  mods(false, create, foo),
  { kind: "incompatibleMods", problems: [] },
  { kind: "oldJava", needed: 21 },
  { kind: "oldJava", needed: null },
  { kind: "slowTick", seconds: 60 },
  { kind: "slowTick", seconds: null },
  { kind: "unknown", description: "Ticking entity" },
  { kind: "unknown", description: null },
];

test("every cause has its texts in every language, with all their values", () => {
  for (const { texts: { crash } } of Object.values(LANGUAGES)) {
    const { title, text, step } = crash;
    const groups: Record<string, Record<string, string>> = { title, text, step };
    for (const cause of causes) {
      const { values, place, ...names } = crashTextsOf(cause);
      for (const [group, name] of Object.entries(names)) {
        const found = groups[group][name];
        expect(found, `${group}.${name}`).toBeTypeOf("string");
        for (const [, value] of found.matchAll(/\{(\w+)\}/g)) expect(values).toHaveProperty(value);
      }
      if (place) expect(crash.place[place]).toBeTypeOf("string");
    }
  }
});

test("only says that a mod failed when the report says it", () => {
  const { title, values } = crashTextsOf(mods(true, create));
  expect([title, values]).toEqual(["failedMod", { name: "Create" }]);
  expect(crashTextsOf(mods(false, create)).title).toBe("guessedMod");
  expect(crashTextsOf(mods(false, create, foo)).title).toBe("severalMods");
});

test("goes only where the cause can be solved", () => {
  const places = causes.map((cause) => [cause.kind, crashTextsOf(cause).place]);
  expect(Object.fromEntries(places)).toEqual({
    mods: "mods",
    incompatibleMods: "mods",
    outOfMemory: "settings",
    oldJava: "settings",
    damagedWorld: "backups",
    unknown: "backups",
    portInUse: null,
    slowTick: null,
    noFreeMemory: "settings",
    wrongAddress: "settings",
    portDenied: "settings",
    worldInUse: null,
    clientMod: "mods",
    newJava: "settings",
    duplicateMod: "mods",
  });
});

test("another version of the loader is not solved in the folder of the mods", () => {
  expect(crashTextsOf(incompatible("missing")).step).toBe("incompatibleMods");
  expect(crashTextsOf(incompatible("platform", "platform")).step).toBe("platform");
  expect(crashTextsOf(incompatible("missing", "platform")).step).toBe("mixedMods");
});

test("a mod that uses the game of the players may have blocks, so the advice has the backup", () => {
  const { step } = crashTextsOf(mods(true, create));
  for (const isSure of [true, false]) {
    const texts = crashTextsOf(clientMod(isSure, create));
    expect([texts.text, texts.step]).toEqual(["clientMod", step]);
  }
  expect(crashTextsOf(clientMod(false, create)).title).toBe("guessedMod");
  // Nobody can remove the file of a mod without a name
  const { title, step: other } = crashTextsOf(clientMod(false));
  expect([title, other]).toEqual(["someClientMod", "someClientMod"]);
});

test("does not say to start a server that the app has already started", () => {
  const unknown: CrashCause = { kind: "unknown", description: null };
  expect([crashTextsOf(unknown).step, crashTextsOf(unknown).place]).toEqual(["unknown", "backups"]);
  const { title, step, place } = crashTextsOf(unknown, true);
  expect([title, step, place]).toEqual(["unknown", "ifAgain", null]);
  const described = crashTextsOf({ ...unknown, description: "Ticking entity" }, true);
  expect([described.text, described.step]).toEqual(["described", "ifAgain"]);
  const memory: CrashCause = { kind: "outOfMemory" };
  expect(crashTextsOf(memory, true)).toEqual(crashTextsOf(memory));
  for (const { texts: { crash } } of Object.values(LANGUAGES)) expect(crash.step).toHaveProperty("ifAgain");
});

test("only talks about 64 bits when Java can be the reason", () => {
  expect(crashTextsOf({ kind: "noFreeMemory", mayNeed64Bits: true }).step).toBe("noFreeMemory64");
  expect(crashTextsOf({ kind: "noFreeMemory", mayNeed64Bits: false }).step).toBe("noFreeMemory");
});

test("the texts have every kind of problem between two mods", () => {
  for (const { texts: { crash } } of Object.values(LANGUAGES)) {
    expect(Object.keys(crash.problem).sort()).toEqual([
      "conflict",
      "missing",
      "platform",
      "wrongVersion",
    ]);
  }
});
