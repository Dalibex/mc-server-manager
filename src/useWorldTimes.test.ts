import { afterEach, expect, test, vi } from "vitest";
import { effectScope, shallowRef } from "vue";
import * as api from "./api";
import type { ServerState } from "./api";
import { sinceSave, timesMemory, timesNow, useWorldTimes } from "./useWorldTimes";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));
afterEach(() => void vi.useRealTimers());

const state = (name: string) => ({ state: name, reason: null }) as ServerState;
const times = { total: 3600, saved: 1000, lastLine: 1060 };

test("a closed server says when it wrote its last line", () => {
  expect(timesNow(times, state("stopped"), 0)).toEqual({ total: 3_600_000, closed: 1_060_000 });
  expect(timesNow({ ...times, lastLine: null }, state("stopped"), 0)?.closed).toBe(1_000_000);
});

test("the total does not go back while the server closes", () => {
  const running = timesNow(times, state("running"), 90_000);
  expect(running).toEqual({ total: 3_690_000, closed: null });
  expect(timesNow(times, state("stopping"), 90_000)).toEqual(running);
});

test("counts since the last save, but not the pauses or the time to load", () => {
  expect(sinceSave(times, 0, 1_090_000)).toBe(90_000);
  expect(sinceSave(times, 1_080_000, 1_090_000)).toBe(10_000);
  expect(sinceSave(times, 0, 1_000_000 + 8 * 3_600_000)).toBe(330_000);
  // The clock of the container can be a bit ahead
  expect(sinceSave(times, 0, 990_000)).toBe(0);
  expect(sinceSave({ ...times, saved: null }, 0, 9e9)).toBe(0);
});

test("without a state or a world there is nothing to say", () => {
  expect(timesNow(times, undefined, 0)?.closed).toBeNull();
  expect(timesNow(null, state("stopped"), 0)).toBeNull();
});

/** The page of two servers. The times are in seconds. */
function open(saved: number, memory = timesMemory()) {
  vi.useFakeTimers();
  vi.spyOn(api, "worldTimes").mockResolvedValue({ total: 3600, saved, lastLine: null });
  const servers = {
    one: { path: "one", data: "one" } as api.Server,
    two: { path: "two", data: "two" } as api.Server,
  };
  const server = shallowRef(servers.one);
  const current = shallowRef(state("stopped"));
  const now = shallowRef(0);
  const scope = effectScope();
  const times = scope.run(() =>
    useWorldTimes(
      () => server.value,
      () => current.value,
      () => now.value,
      memory,
    ),
  )!;
  const show = async (name: "one" | "two", status: string, second: number, started?: number) => {
    server.value = servers[name];
    const usage = started === undefined ? null : { started };
    current.value = { ...state(status), usage } as ServerState;
    now.value = second * 1000;
    await vi.advanceTimersByTimeAsync(0);
    return times.value && times.value.total / 1000 - 3600;
  };
  const setWork = async (kind: "restore" | null) => {
    current.value = { ...state("stopped"), work: kind && { kind } } as ServerState;
    await vi.advanceTimersByTimeAsync(0);
  };
  return { show, setWork, close: () => scope.stop() };
}

test("the total stays the same after the user looks at another server", async () => {
  const { show, close } = open(1000);
  await show("one", "starting", 1100, 1090);
  expect(await show("one", "running", 1150, 1090)).toBe(0);
  expect(await show("one", "running", 1160, 1090)).toBe(10);
  await show("two", "stopped", 1170);
  expect(await show("one", "running", 1180, 1090)).toBe(30);

  // It started again while the user looked at the other one, so the time before does not count
  await show("two", "stopped", 1200);
  expect(await show("one", "running", 1300, 1250)).toBe(30);
  close();
});

test("the total stays the same after the user goes to the home page", async () => {
  const memory = timesMemory();
  const before = open(1000, memory);
  await before.show("one", "starting", 1100, 1090);
  expect(await before.show("one", "running", 1400, 1090)).toBe(0);
  expect(await before.show("one", "running", 1650, 1090)).toBe(250);
  before.close();
  const after = open(1000, memory);
  expect(await after.show("one", "running", 1660, 1090)).toBe(260);
  after.close();
});

test("a save that says less than the page does not move the total back", async () => {
  const { show, close, setWork } = open(1000);
  expect(await show("one", "running", 1100)).toBe(100);
  // Paused without players, the game has only counted ten seconds more
  vi.mocked(api.worldTimes).mockResolvedValue({ total: 3610, saved: 1100, lastLine: null });
  await vi.advanceTimersByTimeAsync(30_000);
  expect(await show("one", "running", 1101)).toBe(100);

  // The world of a backup is another one
  await show("one", "stopped", 1200);
  vi.mocked(api.worldTimes).mockResolvedValue({ total: 3000, saved: 500, lastLine: null });
  await setWork("restore");
  await setWork(null);
  expect(await show("one", "stopped", 1201)).toBe(-600);
  close();
});

test("the total of an older backup counts after a restore", async () => {
  const { show, close, setWork } = open(1000);
  expect(await show("one", "stopped", 1100)).toBe(0);
  // During the restore, the world is still the one of before
  await setWork("restore");
  await vi.advanceTimersByTimeAsync(60_000);
  vi.mocked(api.worldTimes).mockResolvedValue({ total: 600, saved: 500, lastLine: null });
  await setWork(null);
  expect(await show("one", "stopped", 1201)).toBe(-3000);
  close();
});

test("without the time when it was ready, the total waits for a save of this start", async () => {
  const before = open(1000);
  expect(await before.show("one", "running", 1300, 1090)).toBe(0);
  before.close();
  const after = open(1200);
  expect(await after.show("one", "running", 1300, 1090)).toBe(100);
  after.close();
});
