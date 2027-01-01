import { expect, test } from "vitest";
import type { ComposeOption, ComposeOptions, GameOptions } from "./api";
import { changeable, composeFields } from "./composeFields";
import { isValid } from "./gameFields";
import en from "./locales/en.json";
import es from "./locales/es.json";

const NAMES = {
  basic: [
    "MEMORY",
    "MAX_PLAYERS",
    "DIFFICULTY",
    "MOTD",
    "VIEW_DISTANCE",
    "PVP",
    "ENABLE_WHITELIST",
    "ONLINE_MODE",
  ],
  advanced: [
    "SIMULATION_DISTANCE",
    "ENABLE_COMMAND_BLOCK",
    "ALLOW_FLIGHT",
    "JVM_OPTS",
    "USE_AIKAR_FLAGS",
  ],
};
const MISSING: ComposeOption = { value: null, obstacle: null };

/** The answer of the core for a file with these options. */
function file(options: Record<string, ComposeOption>, kind = MISSING): ComposeOptions {
  const missing = [...NAMES.basic, ...NAMES.advanced].map((name) => [name, MISSING]);
  const all = { ...Object.fromEntries(missing), ...options };
  return { stamp: "1", kind, version: MISSING, options: all };
}
const found = (value: string): ComposeOption => ({ value, obstacle: null });
const basicOf = (options: ComposeOptions, name: string, used: GameOptions | null = {}) =>
  composeFields(options, used, "basic").find(({ key }) => key === name)!;

test("shows every option in its order, with the value of the image if the file has none", () => {
  const all = file({ MEMORY: found("6G"), PVP: found("false") });
  for (const group of ["basic", "advanced"] as const) {
    expect(composeFields(all, {}, group).map(({ key }) => key)).toEqual(NAMES[group]);
  }
  expect(basicOf(all, "MEMORY")).toMatchObject({ value: "6G", origin: "file" });
  expect(basicOf(all, "MAX_PLAYERS")).toMatchObject({ value: "20", origin: "image" });
});

test("shows what the server uses for an option that is not in the file", () => {
  const all = file({ PVP: found("false"), ONLINE_MODE: { value: null, obstacle: { code: "variable" } } });
  const used = { "max-players": "50", pvp: "true", "white-list": "true", "online-mode": "true" };
  expect(basicOf(all, "MAX_PLAYERS", used)).toMatchObject({ value: "50", origin: "server" });
  expect(basicOf(all, "ENABLE_WHITELIST", used)).toMatchObject({ value: "true", origin: "server" });
  // The image writes this one in the server when it starts
  expect(basicOf(all, "PVP", used)).toMatchObject({ value: "false", origin: "file" });
  expect(basicOf(all, "ONLINE_MODE", used).value).toBe("");
  // This version of the game does not have it
  expect(basicOf(all, "VIEW_DISTANCE", used)).toMatchObject({ value: "10", origin: "image" });
  // Without the file of the server, only a new one has that value for sure
  expect(basicOf(all, "MAX_PLAYERS", null)).toMatchObject({ value: "20", origin: "newServer" });
  expect(basicOf(all, "MEMORY", null)).toMatchObject({ value: "1G", origin: "image" });
  // An old server has the number of the difficulty
  const old = basicOf(all, "DIFFICULTY", { difficulty: "3" });
  expect(old).toMatchObject({ value: "3", control: { kind: "choice", isOld: true } });
  // Only what is in the file is already saved
  expect(changeable(composeFields(all, used, "basic"))).toEqual({
    MEMORY: null,
    MAX_PLAYERS: null,
    DIFFICULTY: null,
    MOTD: null,
    VIEW_DISTANCE: null,
    PVP: "false",
    ENABLE_WHITELIST: null,
  });
});

test("uses the same fields as the options of the game", () => {
  const all = file({ MAX_PLAYERS: found("many"), DIFFICULTY: found("2") });
  expect(basicOf(all, "MAX_PLAYERS").control).toEqual({ kind: "number", min: 1, max: 10_000 });
  expect(basicOf(all, "DIFFICULTY").control).toMatchObject({ kind: "choice", isOld: true });
  expect(basicOf(all, "ENABLE_WHITELIST")).toMatchObject({
    control: { kind: "switch" },
    texts: "white-list",
  });
  expect(basicOf(all, "MOTD").control).toEqual({ kind: "motd" });
});

test("the message of the image has the type of the server", () => {
  const motd = (kind?: ComposeOption) => basicOf(file({}, kind), "MOTD").value;
  expect(motd()).toBe("A Vanilla Minecraft Server powered by Docker");
  expect(motd(found("PAPER"))).toBe("A Paper Minecraft Server powered by Docker");
  expect(motd({ value: null, obstacle: { code: "variable" } })).toBe("");
});

test("an option with an obstacle has no default and no change", () => {
  const all = file({
    MEMORY: { value: null, obstacle: { code: "variable" } },
    MOTD: { value: "One\nTwo", obstacle: { code: "shape" } },
    PVP: { value: null, obstacle: { code: "overruled", detail: "SKIP_SERVER_PROPERTIES" } },
  });
  expect(basicOf(all, "MEMORY")).toMatchObject({ value: "", origin: "file" });
  expect(basicOf(all, "MOTD").value).toBe("One\nTwo");
  const values = changeable(composeFields(all, { pvp: "true" }, "basic"));
  for (const name of ["MEMORY", "MOTD", "PVP"]) expect(values).not.toHaveProperty(name);
});

test("notices an amount of memory that the core would refuse", () => {
  const memory = basicOf(file({}), "MEMORY");
  for (const text of ["4G", "1536M", "6 GB", "8"]) expect(isValid(memory, text), text).toBe(true);
  for (const text of ["", "100 MB", "50%", "lots"]) expect(isValid(memory, text), text).toBe(false);
});

test("explains every option in both languages", () => {
  const all = file({});
  const fields = [...composeFields(all, {}, "basic"), ...composeFields(all, {}, "advanced")];
  for (const { game } of [en, es]) {
    const texts: Record<string, unknown> = game.options;
    const names = fields.map((field) => field.texts ?? "");
    expect(names.filter((name) => !texts[name] || !texts[`${name}-text`])).toEqual([]);
  }
});
