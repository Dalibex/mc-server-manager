import { beforeEach, expect, test, vi } from "vitest";
import * as api from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const stored = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (key: string) => stored.get(key) ?? null,
  setItem: (key: string, value: string) => stored.set(key, value),
});

beforeEach(() => {
  vi.resetModules();
  stored.clear();
});

test("two quick changes keep both", async () => {
  const saved: api.Preferences[] = [];
  const { savePreferences } = await import("./api");
  vi.mocked(await import("@tauri-apps/api/core")).invoke.mockImplementation(async (_, args) => {
    await new Promise((resolve) => setTimeout(resolve, 1));
    saved.push((args as { preferences: api.Preferences }).preferences);
  });
  expect(savePreferences).toBeTypeOf("function");
  const { changePreferences, preferences } = await import("./preferences");
  await Promise.all([changePreferences({ theme: "light" }), changePreferences({ language: "en" })]);
  expect(saved[1]).toMatchObject({ theme: "light", language: "en" });
  expect(preferences.value).toMatchObject({ theme: "light", language: "en" });
});

test("a change that fails does not stay, and the next one works", async () => {
  const { invoke } = vi.mocked(await import("@tauri-apps/api/core"));
  const { changePreferences, preferences } = await import("./preferences");
  invoke.mockRejectedValueOnce("code:denied");
  await expect(changePreferences({ stayInTray: false })).rejects.toBe("code:denied");
  expect(preferences.value.stayInTray).toBe(true);
  invoke.mockResolvedValue(undefined);
  await changePreferences({ stayInTray: false });
  expect(preferences.value.stayInTray).toBe(false);
});

test("starts with the last look, and ignores a strange one", async () => {
  stored.set("last-look", "light xx");
  const first = await import("./preferences");
  expect(first.preferences.value).toMatchObject({ theme: "light", language: "system" });
  vi.resetModules();
  stored.set("last-look", "{");
  const second = await import("./preferences");
  expect(second.preferences.value.theme).toBe("system");
});

test("the last look also has the color and what the user turned off", async () => {
  const look = async (text: string) => {
    vi.resetModules();
    stored.set("last-look", text);
    const { accent, animations, effects } = (await import("./preferences")).preferences.value;
    return [accent, animations, effects];
  };
  expect(await look("dark es copper still flat")).toEqual(["copper", false, false]);
  expect(await look("dark es diamond flat")).toEqual(["diamond", true, false]);
  // From before the colors, and from another version
  expect(await look("dark es")).toEqual(["amethyst", true, true]);
  expect(await look("dark es ruby")).toEqual(["amethyst", true, true]);
});

test("takes from the core only what is a preference", async () => {
  const { preferences, setPreferences } = await import("./preferences");
  const chosen: api.Preferences = {
    showSkins: true,
    theme: "light",
    accent: "cherry",
    language: "en",
    stayInTray: false,
    findUpdates: false,
    animations: false,
    effects: false,
    hardwareAcceleration: false,
  };
  setPreferences(Object.assign({ serversFolder: "C:/servers" }, chosen));
  expect(preferences.value).toEqual(chosen);
});
