import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";
import * as api from "./api";
import { useGameOptions } from "./useGameOptions";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock("vue", async (original) => {
  const vue = await original<typeof import("vue")>();
  // Without a component, nothing is mounted
  return { ...vue, onMounted: (start: () => void) => start() };
});

let file: Record<string, string>;
const listeners = new Set<() => void>();

beforeEach(() => {
  file = { motd: "Hi", "max-players": "20" };
  listeners.clear();
  vi.stubGlobal("window", {
    addEventListener: (_: string, listener: () => void) => listeners.add(listener),
    removeEventListener: (_: string, listener: () => void) => listeners.delete(listener),
  });
  vi.spyOn(api, "gameOptions").mockImplementation(async () => ({ ...file }));
  vi.spyOn(api, "changeGameOptions").mockImplementation(async (_, changes) => {
    file = { ...file, ...(changes as Record<string, string>) };
  });
});
afterEach(() => void vi.unstubAllGlobals());

async function open(path: string) {
  const scope = effectScope();
  const options = scope.run(() =>
    useGameOptions(
      () => ({ path }) as api.Server,
      () => true,
    ),
  )!;
  await vi.waitFor(() => expect(options.saved.value).not.toBeNull());
  return { ...options, close: () => scope.stop() };
}

test("keeps what the user changes while a save is on its way", async () => {
  const options = await open("one");
  options.change("motd", "Bye");
  const saving = options.save();
  options.change("max-players", "30");
  options.change("motd", "Bye bye");
  await saving;
  expect(file).toEqual({ motd: "Bye", "max-players": "20" });
  expect(options.changes.value).toEqual({ motd: "Bye bye", "max-players": "30" });
  // The first value again is not a change
  options.change("max-players", "20");
  expect(options.changeCount.value).toBe(1);

  // But it is one while another value is on its way to the file
  const again = options.save();
  options.change("motd", "Bye");
  await again;
  expect(file.motd).toBe("Bye bye");
  expect(options.changes.value).toEqual({ motd: "Bye" });
});

test("keeps the changes while the user looks at another tab", async () => {
  const first = await open("two");
  first.change("motd", "Bye");
  first.close();
  expect(listeners.size).toBe(0);
  const again = await open("two");
  expect(again.changes.value).toEqual({ motd: "Bye" });
  expect((await open("three")).changes.value).toEqual({});
  again.discard();
  expect(again.changeCount.value).toBe(0);
});

test("reads the file again when the user comes back from the editor", async () => {
  const options = await open("four");
  options.change("motd", "Mine");
  options.change("max-players", "50");
  file = { motd: "Theirs", "max-players": "50", pvp: "true" };
  for (const listener of listeners) listener();
  await vi.waitFor(() => expect(options.saved.value?.pvp).toBe("true"));
  expect(options.changes.value).toEqual({ motd: "Mine" });

  // The option is not in the file any more
  file = { pvp: "true" };
  for (const listener of listeners) listener();
  await vi.waitFor(() => expect(options.changeCount.value).toBe(0));
});
