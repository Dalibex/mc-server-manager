import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";
import * as api from "./api";
import { isPlayerName, usePlayerLists } from "./usePlayerLists";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock("vue", async (original) => {
  const vue = await original<typeof import("vue")>();
  // Without a component, nothing is mounted
  return { ...vue, onMounted: (start: () => void) => start() };
});

const files = { whitelist: ["Ana"], operators: ["Leo", "leo"], banned: [] as string[] };
beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(api, "playerLists").mockImplementation(async () => ({ ...files }));
  vi.spyOn(api, "gameOptions").mockResolvedValue({ "white-list": "true" });
});
afterEach(() => void vi.useRealTimers());

async function open(data: string | null) {
  const server = { path: "one", data } as api.Server;
  const lists = effectScope().run(() => usePlayerLists(() => server, () => undefined))!;
  await vi.advanceTimersByTimeAsync(0);
  return lists;
}

test("shows a player once, and says when the server did not add somebody", async () => {
  const send = vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const { lists, isWhitelistOn, has, add, error } = await open("folder");
  expect(lists.value?.operators).toEqual(["leo"]);
  expect(isWhitelistOn.value).toBe(true);
  expect(has("operators", "LEO")).toBe(true);

  const adding = add("banned", "Bob");
  await vi.advanceTimersByTimeAsync(1000);
  expect(await adding).toBe(false);
  expect(send).toHaveBeenLastCalledWith(expect.anything(), "ban Bob");
  expect(error.value).toBe("access.notAdded");
});

test("does not check the files that it cannot reach", async () => {
  vi.spyOn(api, "sendCommand").mockResolvedValue("Banned Bob");
  const { lists, add, error } = await open(null);
  const adding = add("banned", "Bob");
  await vi.advanceTimersByTimeAsync(1000);
  expect(await adding).toBe(true);
  expect([lists.value, error.value]).toEqual([null, null]);
});

test("a name cannot be another command", () => {
  for (const name of ["Ana", ".Bedrock_1", "*a"]) expect(isPlayerName(name)).toBe(true);
  for (const name of ["", "@a", "Ana Leo", "Ana\nstop", "a".repeat(17), "§aAna"]) {
    expect(isPlayerName(name), name).toBe(false);
  }
});
