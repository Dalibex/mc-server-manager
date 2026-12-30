import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import { useOnlinePlayers } from "./useOnlinePlayers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const player = (name: string) => ({ name, uuid: `id-${name}`, lastSeen: null });

function open(players: api.ServerState["players"], control: api.ServerState["control"] = "rcon") {
  const server = shallowRef({ path: "one" } as api.Server);
  const state = shallowRef({ state: "running", control, players } as api.ServerState);
  const scope = effectScope();
  const { online, count } = scope.run(() =>
    useOnlinePlayers(
      () => server.value,
      () => state.value,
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
