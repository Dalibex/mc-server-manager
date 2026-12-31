import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import { playersMemory, useOnlinePlayers } from "./useOnlinePlayers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const player = (name: string) => ({ name, uuid: `id-${name}`, lastSeen: null });

function open(
  players: api.ServerState["players"],
  control: api.ServerState["control"] = "rcon",
  memory = playersMemory(),
) {
  const server = shallowRef({ path: "one" } as api.Server);
  const state = shallowRef({ state: "running", control, players } as api.ServerState);
  const scope = effectScope();
  const { online, count } = scope.run(() =>
    useOnlinePlayers(
      () => server.value,
      () => state.value,
      memory,
    ),
  )!;
  const names = () => online.value.map(({ name }) => name);
  return { server, state, names, count, close: () => scope.stop() };
}

test("asks only when a player hides the name, and again when somebody joins", async () => {
  const ask = vi.spyOn(api, "onlinePlayers").mockResolvedValue([player("Ana"), player("Leo")]);
  const { state, names, count, close } = open({ online: 1, max: 9, names: ["Ana"] });
  await vi.advanceTimersByTimeAsync(60_000);
  expect(ask).not.toHaveBeenCalled();
  expect(names()).toEqual(["Ana"]);

  state.value = {
    ...state.value,
    players: { online: 2, max: 9, names: ["Ana", "Anonymous Player"] },
  };
  await nextTick();
  await vi.advanceTimersByTimeAsync(0);
  expect(ask).toHaveBeenCalledTimes(1);
  expect([names(), count.value]).toEqual([["Ana", "Leo"], 2]);

  // The game changes the order of the names, and one ping gets lost
  const orders = [["Anonymous Player", "Ana"], ["Ana", "Anonymous Player"]];
  for (let round = 0; round < 12; round++) {
    state.value = { ...state.value, players: { online: 2, max: 9, names: orders[round % 2] } };
    await vi.advanceTimersByTimeAsync(2500);
    state.value = { ...state.value, players: null };
    await vi.advanceTimersByTimeAsync(2500);
  }
  expect(ask.mock.calls.length).toBeLessThanOrEqual(3);
  state.value = { ...state.value, players: { online: 2, max: 9, names: orders[0] } };
  expect(names()).toEqual(["Ana", "Leo"]);

  // The one who hides the name leaves
  state.value = { ...state.value, players: { online: 1, max: 9, names: ["Ana"] } };
  expect(names()).toEqual(["Ana"]);
  close();
});

test("counts the players of a server that does not tell them", async () => {
  vi.spyOn(api, "onlinePlayers").mockResolvedValue([player("Ana")]);
  const { names, count, server, close } = open(null);
  expect(count.value).toBeNull();
  await vi.advanceTimersByTimeAsync(0);
  expect([names(), count.value]).toEqual([["Ana"], 1]);

  // The answer is not the one of another server
  server.value = { path: "two" } as api.Server;
  expect([names(), count.value]).toEqual([[], null]);
  close();
});

test("keeps the answer of each server while the user looks at another one", async () => {
  vi.spyOn(api, "onlinePlayers").mockImplementation(async ({ path }) => {
    await new Promise((resolve) => setTimeout(resolve, 100));
    return path === "one" ? [player("Ana"), player("Leo")] : [player("Bob")];
  });
  const { server, names, close } = open({ online: 2, max: 9, names: ["Ana", "Anonymous Player"] });
  await vi.advanceTimersByTimeAsync(50);
  // The answer of the first one arrives when nobody looks at it
  server.value = { path: "two" } as api.Server;
  await vi.advanceTimersByTimeAsync(3000);
  expect(names()).toEqual(["Bob"]);
  server.value = { path: "one" } as api.Server;
  await nextTick();
  expect(names()).toEqual(["Ana", "Leo"]);
  close();
});

test("keeps the names that it has when the app cannot ask", async () => {
  const ask = vi.spyOn(api, "onlinePlayers").mockRejectedValue("code:timeout");
  const hidden = { online: 2, max: 9, names: ["Ana", "Anonymous Player"] };
  const { names, count, close } = open(hidden);
  await vi.advanceTimersByTimeAsync(0);
  expect([names(), count.value]).toEqual([["Ana"], 2]);
  close();

  ask.mockClear();
  open(hidden, "none").close();
  await vi.advanceTimersByTimeAsync(0);
  expect(ask).not.toHaveBeenCalled();
});

test("does not ask more because the user goes to the home page and comes back", async () => {
  const ask = vi.spyOn(api, "onlinePlayers").mockResolvedValue([player("Ana"), player("Leo")]);
  ask.mockClear();
  const memory = playersMemory();
  const hidden = { online: 2, max: 9, names: ["Ana"] };
  for (let visit = 0; visit < 5; visit++) {
    const { names, close } = open(hidden, "rcon", memory);
    await vi.advanceTimersByTimeAsync(1000);
    expect(names()).toEqual(["Ana", "Leo"]);
    close();
  }
  expect(ask).toHaveBeenCalledTimes(1);
});
