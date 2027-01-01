import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, shallowRef } from "vue";
import * as api from "./api";
import { hasLeft, usePlayHours, type Connected } from "./usePlayHours";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

const hour = { hour: 1, minutes: 60, playerMinutes: 0 };
const ana = { name: "Ana", uuid: "1", played: 60, lastSeen: null };
beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(api, "playHours").mockResolvedValue([hour]);
  vi.spyOn(api, "playerTimes").mockResolvedValue([ana]);
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

async function open(data: string | null) {
  const server = { path: "one", data } as api.Server;
  const online = shallowRef<Connected | null>(null);
  const scope = effectScope();
  const found = scope.run(() => usePlayHours(() => server, () => online.value))!;
  await vi.advanceTimersByTimeAsync(0);
  /** The names of the next look at the server. */
  const change = async (names: readonly string[] | null) => {
    online.value = names && { names, count: names.length };
    await vi.advanceTimersByTimeAsync(0);
  };
  return { ...found, change, close: () => scope.stop() };
}

test("reads the hours each minute, and the players every five", async () => {
  const { hours, times, close } = await open("folder");
  expect([hours.value, times.value]).toEqual([[hour], [ana]]);
  await vi.advanceTimersByTimeAsync(4 * 60_000);
  expect(api.playHours).toHaveBeenCalledTimes(5);
  expect(api.playerTimes).toHaveBeenCalledTimes(1);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(api.playerTimes).toHaveBeenCalledTimes(2);
  close();
  await vi.advanceTimersByTimeAsync(60 * 60_000);
  expect(api.playHours).toHaveBeenCalledTimes(6);
  expect(api.playerTimes).toHaveBeenCalledTimes(2);
});

test("only reads the players again when one leaves", async () => {
  const { change, close } = await open("folder");
  await vi.advanceTimersByTimeAsync(60_000);
  await change(["Ana"]);
  await change(["Ana", "Leo", "Bob"]);
  // The game changes the order of the names all the time, and some answers get lost
  await change(["Bob", "Ana", "Leo"]);
  await change(null);
  await change(["Leo", "Bob", "Ana"]);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(api.playerTimes).toHaveBeenCalledTimes(1);

  await change(["Leo", "Ana"]);
  expect(api.playerTimes).toHaveBeenCalledTimes(2);
  // The next one waits until 30 seconds after the last read, also if more players leave
  await vi.advanceTimersByTimeAsync(10_000);
  await change(["Leo"]);
  await vi.advanceTimersByTimeAsync(10_000);
  await change([]);
  await vi.advanceTimersByTimeAsync(9_000);
  expect(api.playerTimes).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(1_000);
  expect(api.playerTimes).toHaveBeenCalledTimes(3);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(api.playerTimes).toHaveBeenCalledTimes(3);

  await change(["Ana"]);
  await change([]);
  expect(api.playerTimes).toHaveBeenCalledTimes(4);
  await change(["Ana"]);
  await change([]);
  close();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(api.playerTimes).toHaveBeenCalledTimes(4);
});

test("without all the names, somebody has left when there are fewer players", () => {
  const twelve = (first: number) => Array.from({ length: 12 }, (_, index) => `P${first + index}`);
  // The game gives twelve names of the twenty, and other ones each time
  expect(hasLeft({ names: twelve(0), count: 20 }, { names: twelve(5), count: 20 })).toBe(false);
  expect(hasLeft({ names: twelve(0), count: 20 }, { names: twelve(5), count: 21 })).toBe(false);
  expect(hasLeft({ names: twelve(0), count: 20 }, { names: twelve(0), count: 19 })).toBe(true);
  // One of the two hides the name
  expect(hasLeft({ names: ["Ana"], count: 2 }, { names: ["Ana"], count: 1 })).toBe(true);
  expect(hasLeft({ names: ["Ana"], count: 2 }, { names: ["Ana", "Leo"], count: 2 })).toBe(false);
  // With all of them, one leaves and another one comes
  expect(hasLeft({ names: ["Ana"], count: 1 }, { names: ["Leo"], count: 1 })).toBe(true);
  expect(hasLeft({ names: ["Ana"], count: 1 }, { names: [], count: 0 })).toBe(true);
});

test("an error keeps what the page had, and goes away with the next answer", async () => {
  const { times, timesError, close } = await open("folder");
  vi.mocked(api.playerTimes).mockRejectedValueOnce("code:denied");
  await vi.advanceTimersByTimeAsync(5 * 60_000);
  expect([times.value, timesError.value]).toEqual([[ana], "code:denied"]);
  await vi.advanceTimersByTimeAsync(5 * 60_000);
  expect(timesError.value).toBeNull();
  close();
});

test("without the files of the world, there are only the hours", async () => {
  const { hours, times, timesError, close } = await open(null);
  expect(hours.value).toEqual([hour]);
  expect([times.value, timesError.value]).toEqual([null, null]);
  expect(api.playerTimes).not.toHaveBeenCalled();
  close();
});
