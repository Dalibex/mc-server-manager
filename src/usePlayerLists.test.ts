import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, shallowRef } from "vue";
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
  files.operators = ["Leo", "leo"];
  files.banned = [];
  vi.useFakeTimers();
  vi.spyOn(api, "playerLists").mockImplementation(async () => ({ ...files }));
  vi.spyOn(api, "gameOptions").mockResolvedValue({ "white-list": "true" });
});
afterEach(() => void vi.useRealTimers());

async function open(data: string | null) {
  const server = { path: "one", data } as api.Server;
  const state = shallowRef<api.ServerState>();
  const lists = effectScope().run(() => usePlayerLists(() => server, () => state.value))!;
  await vi.advanceTimersByTimeAsync(0);
  /** The page reads the files by itself when the server changes its state. */
  const changeState = async (name: string) => {
    state.value = { state: name } as api.ServerState;
    await vi.advanceTimersByTimeAsync(0);
  };
  return { ...lists, changeState };
}

test("shows a player once, and says when the server did not add somebody", async () => {
  const send = vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const { lists, isWhitelistOn, has, add, error } = await open("folder");
  expect(lists.value?.operators).toEqual(["leo"]);
  expect(isWhitelistOn.value).toBe(true);
  expect(has("operators", "LEO")).toBe(true);

  const adding = add("banned", "Bob");
  await vi.advanceTimersByTimeAsync(5000);
  expect(error.value).toBeNull();
  await vi.advanceTimersByTimeAsync(4000);
  expect(await adding).toBe(false);
  expect(send).toHaveBeenLastCalledWith(expect.anything(), "ban Bob");
  expect(error.value).toBe("access.notAdded");
});

test("a busy server can write its files some seconds after the command", async () => {
  vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const { add, error, isBusy } = await open("folder");
  setTimeout(() => (files.banned = ["Bob"]), 4500);
  const adding = add("banned", "bob");
  await vi.advanceTimersByTimeAsync(4000);
  expect(isBusy.value).toBe(true);
  await vi.advanceTimersByTimeAsync(1000);
  expect(await adding).toBe(true);
  expect([error.value, isBusy.value]).toEqual([null, false]);
});

test("waits also for a player who leaves a list, and says when nothing changed", async () => {
  vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const { remove, has, error } = await open("folder");
  setTimeout(() => (files.operators = []), 3500);
  const removing = remove("operators", "Leo");
  await vi.advanceTimersByTimeAsync(4000);
  await removing;
  expect([has("operators", "Leo"), error.value]).toEqual([false, null]);

  const failing = remove("whitelist", "Ana");
  await vi.advanceTimersByTimeAsync(8000);
  await failing;
  expect(error.value).toBe("access.notRemoved");
});

test("waits until the file says that the whitelist is off", async () => {
  const send = vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const { switchWhitelist, isWhitelistOn, error } = await open("folder");
  setTimeout(() => vi.mocked(api.gameOptions).mockResolvedValue({ "white-list": "false" }), 3500);
  const switching = switchWhitelist();
  await vi.advanceTimersByTimeAsync(4000);
  await switching;
  expect(send).toHaveBeenLastCalledWith(expect.anything(), "whitelist off");
  expect([isWhitelistOn.value, error.value]).toEqual([false, null]);

  const failing = switchWhitelist();
  await vi.advanceTimersByTimeAsync(8000);
  await failing;
  expect(error.value).toBe("access.notSwitched");
});

test("what the page reads by itself does not hide what the user did", async () => {
  const send = vi.spyOn(api, "sendCommand").mockRejectedValueOnce("code:denied");
  const { send: kick, error, isBusy, changeState } = await open("folder");
  await kick("kick Ana");
  expect(error.value).toBe("errors.denied");
  await changeState("starting");
  expect(error.value).toBe("errors.denied");

  send.mockResolvedValue(null);
  const kicking = kick("kick Ana");
  await changeState("running");
  expect([error.value, isBusy.value]).toEqual([null, true]);
  await vi.advanceTimersByTimeAsync(1000);
  await kicking;
  expect(isBusy.value).toBe(false);
});

test("a good reading deletes the error of another reading", async () => {
  const { error, changeState } = await open("folder");
  vi.mocked(api.playerLists).mockRejectedValueOnce("code:notFound");
  await changeState("starting");
  expect(error.value).toBe("errors.notFound");
  await changeState("running");
  expect(error.value).toBeNull();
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
