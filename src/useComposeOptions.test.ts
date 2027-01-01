import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";
import * as api from "./api";
import { useComposeOptions } from "./useComposeOptions";
import { hasDrafts, useGameOptions } from "./useGameOptions";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock("vue", async (original) => {
  const vue = await original<typeof import("vue")>();
  // Without a component, nothing is mounted
  return { ...vue, onMounted: (start: () => void) => start() };
});

let file: Record<string, string>;
let stamp: number;
const listeners = new Set<() => void>();
const MISSING: api.ComposeOption = { value: null, obstacle: null };

beforeEach(() => {
  file = { MEMORY: "4G" };
  stamp = 1;
  listeners.clear();
  vi.stubGlobal("window", {
    addEventListener: (_: string, listener: () => void) => listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) => listeners.delete(listener),
  });
  vi.spyOn(api, "gameOptions").mockResolvedValue({ "max-players": "20" });
  vi.spyOn(api, "composeOptions").mockImplementation(async () => {
    const option = (name: string): api.ComposeOption =>
      file[name]?.startsWith("$")
        ? { value: null, obstacle: { code: "variable" } }
        : { value: file[name] ?? null, obstacle: null };
    const options = { MEMORY: option("MEMORY"), MAX_PLAYERS: option("MAX_PLAYERS") };
    return { stamp: String(stamp), kind: MISSING, version: MISSING, options };
  });
  vi.spyOn(api, "changeComposeOptions").mockImplementation(async (_, seen, changes) => {
    if (seen !== String(stamp)) throw "code:fileChanged";
    file = { ...file, ...(changes as Record<string, string>) };
    stamp += 1;
  });
});
afterEach(() => void vi.unstubAllGlobals());

async function open(path: string, data: string | null = "data") {
  const server = () => ({ path, data }) as api.Server;
  const scope = effectScope();
  const [compose, game] = scope.run(() => [
    useComposeOptions(server, () => true),
    useGameOptions(server, () => true),
  ])!;
  await vi.waitFor(() => expect(compose.all.value).not.toBeNull());
  return { compose, game };
}

test("saves the changes, also of an option that the file does not have", async () => {
  const { compose, game } = await open("one");
  compose.change("MAX_PLAYERS", "30");
  compose.change("MEMORY", "6G");
  // The other file of the same server has its own changes
  expect(game.changeCount.value).toBe(0);
  expect(hasDrafts.value).toBe(true);
  await compose.save();
  expect(file).toEqual({ MEMORY: "6G", MAX_PLAYERS: "30" });
  expect(compose.isSaved.value).toBe(true);
  expect(hasDrafts.value).toBe(false);
  // The next change is over the new file
  compose.change("MEMORY", "8G");
  await compose.save();
  expect(file.MEMORY).toBe("8G");
});

test("the value that the server uses now can also go to the file", async () => {
  vi.mocked(api.gameOptions).mockResolvedValue({ "max-players": "50" });
  const { compose } = await open("four");
  const players = () => compose.basic.value.find(({ key }) => key === "MAX_PLAYERS");
  expect(players()).toMatchObject({ value: "50", origin: "server" });
  compose.change("MAX_PLAYERS", "50");
  expect(compose.changes.value).toEqual({ MAX_PLAYERS: "50" });
  await compose.save();
  expect(file.MAX_PLAYERS).toBe("50");
  expect(players()?.origin).toBe("file");
  expect(compose.changeCount.value).toBe(0);
  // What the file already has is not a change
  compose.change("MAX_PLAYERS", "50");
  expect(compose.changeCount.value).toBe(0);
});

test("shows the values of the image if it cannot read the server", async () => {
  vi.mocked(api.gameOptions).mockRejectedValue("code:denied");
  const unreadable = await open("five");
  expect(unreadable.compose.error.value).toBeNull();
  expect(unreadable.compose.basic.value[1]).toMatchObject({ value: "20", origin: "newServer" });
  vi.mocked(api.gameOptions).mockClear();
  // With a volume of Docker there is no folder. Only the other page asks for it.
  const volume = await open("six", null);
  expect(volume.compose.basic.value[1].origin).toBe("newServer");
  expect(api.gameOptions).toHaveBeenCalledTimes(1);
});

test("a change does not stay when the app can no longer change anything", async () => {
  const { compose } = await open("seven");
  compose.change("MEMORY", "6G");
  expect(hasDrafts.value).toBe(true);
  file = { MEMORY: "${MEMORY}", MAX_PLAYERS: "${PLAYERS}" };
  for (const listener of listeners) listener();
  await vi.waitFor(() => expect(compose.changeCount.value).toBe(0));
  expect(hasDrafts.value).toBe(false);
});

test("shows what another program wrote before it saves over it", async () => {
  const { compose } = await open("two");
  compose.change("MAX_PLAYERS", "30");
  file = { MEMORY: "2G" };
  stamp = 9;
  await compose.save();
  expect(compose.error.value).toBe("errors.fileChanged");
  expect(file).toEqual({ MEMORY: "2G" });
  await vi.waitFor(() => expect(compose.basic.value[0].value).toBe("2G"));
  expect(compose.changes.value).toEqual({ MAX_PLAYERS: "30" });
  await compose.save();
  expect(compose.error.value).toBeNull();
  expect(file).toEqual({ MEMORY: "2G", MAX_PLAYERS: "30" });
});

test("forgets the change of an option that has a variable now", async () => {
  const { compose } = await open("three");
  compose.change("MEMORY", "6G");
  file = { MEMORY: "${MEMORY}" };
  for (const listener of listeners) listener();
  await vi.waitFor(() => expect(compose.changeCount.value).toBe(0));
  expect(compose.basic.value[0].obstacle).toEqual({ code: "variable" });
});
