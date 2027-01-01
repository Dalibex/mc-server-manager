import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, shallowRef } from "vue";
import * as api from "./api";
import { isPlayerName, LISTS, usePlayerLists } from "./usePlayerLists";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock("vue", async (original) => {
  const vue = await original<typeof import("vue")>();
  // Without a component, nothing is mounted
  return { ...vue, onMounted: (start: () => void) => start() };
});

const files = { whitelist: ["Ana"], operators: ["Leo", "leo"], banned: [] as string[] };
beforeEach(() => {
  files.whitelist = ["Ana"];
  files.operators = ["Leo", "leo"];
  files.banned = [];
  vi.useFakeTimers();
  vi.spyOn(api, "playerLists").mockImplementation(async () => ({ ...files }));
  vi.spyOn(api, "gameOptions").mockResolvedValue({ "white-list": "true" });
});
afterEach(() => void vi.useRealTimers());

async function open(data: string | null, runtime: api.Server["runtime"] = "native") {
  const server = { path: "one", data, runtime } as api.Server;
  const state = shallowRef<api.ServerState>();
  const lists = effectScope().run(() => usePlayerLists(() => server, () => state.value))!;
  await vi.advanceTimersByTimeAsync(0);
  /** The page reads the files by itself when the server changes its state. */
  const changeState = async (name: string, work: api.ServerState["work"] = null) => {
    state.value = { state: name, work } as api.ServerState;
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

test("changes the files of the whitelist while the server is closed", async () => {
  const send = vi.spyOn(api, "sendCommand");
  const adding = vi.spyOn(api, "addToWhitelist").mockResolvedValue();
  const removing = vi.spyOn(api, "removeFromWhitelist").mockResolvedValue();
  const changing = vi.spyOn(api, "changeGameOptions").mockResolvedValue();
  const page = await open("folder");
  await page.changeState("stopped");
  expect([page.canChange.value, page.canEditFiles.value]).toEqual([false, true]);
  expect(LISTS.filter(page.canChangeList)).toEqual(["whitelist"]);

  files.whitelist = ["Ana", "Notch"];
  expect(await page.add("whitelist", "notch")).toBe(true);
  expect(adding).toHaveBeenCalledWith(expect.anything(), "notch");
  expect(page.lists.value?.whitelist).toEqual(["Ana", "Notch"]);

  await page.remove("whitelist", "Ana");
  expect(removing).toHaveBeenCalledWith(expect.anything(), "Ana");

  vi.mocked(api.gameOptions).mockResolvedValue({ "white-list": "false" });
  await page.switchWhitelist();
  expect(changing).toHaveBeenCalledWith(expect.anything(), { "white-list": "false" });
  expect([page.isWhitelistOn.value, page.error.value]).toEqual([false, null]);
  expect(send).not.toHaveBeenCalled();
});

test("says why a player is not in the whitelist of a closed server", async () => {
  vi.spyOn(api, "addToWhitelist").mockRejectedValueOnce("code:noAccount");
  const { add, error, isBusy, changeState } = await open("folder");
  await changeState("stopped");
  expect(await add("whitelist", "Nobody")).toBe(false);
  expect([error.value, isBusy.value]).toEqual(["errors.noAccount", false]);
});

test("changes no file of a server with Docker, or of one that can be open", async () => {
  const docker = await open("folder", "docker");
  await docker.changeState("stopped");
  expect(LISTS.some(docker.canChangeList)).toBe(false);

  const native = await open("folder");
  for (const state of ["starting", "stopping", "unknown"]) {
    await native.changeState(state);
    expect(LISTS.some(native.canChangeList), state).toBe(false);
  }
  await native.changeState("running");
  expect(LISTS.every(native.canChangeList)).toBe(true);
});

test("changes no file during a backup, and says that it is the reason", async () => {
  const { changeState, canEditFiles, canChangeList, isClosed } = await open("folder");
  await changeState("stopped", { kind: "backup", stage: null, percent: 0 });
  expect([isClosed.value, canEditFiles.value, canChangeList("whitelist")]).toEqual([true, false, false]);
  await changeState("stopped");
  expect([isClosed.value, canEditFiles.value, canChangeList("whitelist")]).toEqual([true, true, true]);
});

test("reads the switches of the file as the game does", async () => {
  for (const [value, expected] of [[undefined, true], ["TRUE", true], ["false", false], ["", false]] as const) {
    vi.mocked(api.gameOptions).mockResolvedValue({ "online-mode": value });
    const { checksAccounts } = await open("folder");
    expect(checksAccounts.value, value).toBe(expected);
  }
  for (const [value, expected] of [["TRUE", true], ["true", true], ["False", false]] as const) {
    vi.mocked(api.gameOptions).mockResolvedValue({ "white-list": value });
    const { isWhitelistOn } = await open("folder");
    expect(isWhitelistOn.value, value).toBe(expected);
  }
});

test("knows that a server without its options has the whitelist off", async () => {
  vi.mocked(api.gameOptions).mockResolvedValue({});
  const isNew = await open("folder");
  expect([isNew.isWhitelistOn.value, isNew.hasNoSwitch.value]).toEqual([null, true]);
  // Nobody knows it if the file cannot be read
  vi.mocked(api.gameOptions).mockRejectedValue("code:denied");
  const unreadable = await open("folder");
  expect([unreadable.isWhitelistOn.value, unreadable.hasNoSwitch.value]).toEqual([null, false]);
  expect(unreadable.lists.value?.whitelist).toEqual(["Ana"]);
  vi.mocked(api.gameOptions).mockResolvedValue({ "white-list": "false" });
  expect((await open("folder")).hasNoSwitch.value).toBe(false);
});

test("without account check, the capital letters make another player", async () => {
  files.whitelist = ["ana", "Ana", "Ana"];
  files.operators = ["Leo"];
  vi.mocked(api.gameOptions).mockResolvedValue({ "online-mode": "false" });
  vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const { lists, has, remove, error } = await open("folder");
  expect(lists.value?.whitelist).toEqual(["ana", "Ana"]);
  expect([has("operators", "Leo"), has("operators", "leo")]).toEqual([true, false]);

  const removing = remove("whitelist", "ana");
  files.whitelist = ["Ana"];
  await vi.advanceTimersByTimeAsync(1000);
  await removing;
  expect([lists.value?.whitelist, error.value]).toEqual([["Ana"], null]);
});

test("the game can write the name that it remembers, with other capital letters", async () => {
  vi.mocked(api.gameOptions).mockResolvedValue({ "online-mode": "false" });
  vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  for (const list of ["whitelist", "banned"] as const) {
    files[list] = [];
    const { add, error } = await open("folder");
    const adding = add(list, "ana");
    files[list] = ["Ana"];
    await vi.advanceTimersByTimeAsync(1000);
    expect([await adding, error.value], list).toEqual([true, null]);
  }
  // The other player was already there, and nobody has come in
  files.whitelist = ["ana"];
  const { add, error } = await open("folder");
  const failing = add("whitelist", "Ana");
  await vi.advanceTimersByTimeAsync(8000);
  expect([await failing, error.value]).toEqual([false, "access.notAdded"]);
});

test("asks a running server to read its whitelist again", async () => {
  const send = vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const { reloadWhitelist, isReloaded, changeState } = await open("folder");
  await changeState("running");
  const reloading = reloadWhitelist();
  await vi.advanceTimersByTimeAsync(1000);
  await reloading;
  expect(send).toHaveBeenLastCalledWith(expect.anything(), "whitelist reload");
  expect(isReloaded.value).toBe(true);
  await changeState("stopped");
  expect(isReloaded.value).toBe(false);

  send.mockRejectedValueOnce("code:timeout");
  await reloadWhitelist();
  expect(isReloaded.value).toBe(false);
});

test("reads the whitelist as the game does", async () => {
  vi.mocked(api.gameOptions).mockResolvedValue({ "white-list": "TRUE" });
  expect((await open("folder")).isWhitelistOn.value).toBe(true);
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
