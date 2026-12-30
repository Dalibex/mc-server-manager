import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import type { Range } from "./usage";
import { useUsage } from "./useUsage";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const empty = { now: 0, step: 60, points: [], memory: null, cpu: null };

function open(runtime: api.Server["runtime"]) {
  const server = shallowRef({ path: "one", runtime } as api.Server);
  const state = shallowRef({ state: "running", usage: null } as api.ServerState);
  const range = shallowRef<Range>(1440);
  const scope = effectScope();
  const usage = scope.run(() =>
    useUsage(
      () => server.value,
      () => state.value,
      range,
    ),
  )!;
  return { ...usage, server, state, range, close: () => scope.stop() };
}

test("draws the old history with its own minutes until the new one arrives", async () => {
  const ask = vi.spyOn(api, "usageHistory").mockResolvedValue(empty);
  const { view, range, close } = open("native");
  await vi.advanceTimersByTimeAsync(0);
  expect(view.value?.minutes).toBe(1440);

  ask.mockImplementation(async () => {
    await new Promise((resolve) => setTimeout(resolve, 100));
    return empty;
  });
  range.value = 10;
  await vi.advanceTimersByTimeAsync(50);
  expect(view.value?.minutes).toBe(1440);
  await vi.advanceTimersByTimeAsync(60);
  expect(view.value?.minutes).toBe(10);
  close();
});

test("the history does not wait for Docker, and a closed server has no value of now", async () => {
  vi.spyOn(api, "usageHistory").mockResolvedValue(empty);
  const measure = vi.spyOn(api, "dockerUsage").mockImplementation(async () => {
    await new Promise((resolve) => setTimeout(resolve, 1500));
    return { memoryMb: 900, memoryLimitMb: 4096, cpuPermille: 40, started: "2026-12-30T10:00:00Z" };
  });
  const { view, open: now, state, close } = open("docker");
  await vi.advanceTimersByTimeAsync(10);
  expect([view.value !== null, now.value]).toEqual([true, null]);
  await vi.advanceTimersByTimeAsync(1500);
  expect(now.value?.memoryMb).toBe(900);
  // Every five seconds and not with each reading of the history
  await vi.advanceTimersByTimeAsync(13_000);
  expect(measure).toHaveBeenCalledTimes(3);

  measure.mockRejectedValueOnce("code:timeout");
  await vi.advanceTimersByTimeAsync(5500);
  expect(now.value).toBeNull();
  await vi.advanceTimersByTimeAsync(7000);
  expect(now.value?.memoryMb).toBe(900);

  state.value = { state: "stopped", usage: null } as api.ServerState;
  await nextTick();
  expect(now.value).toBeNull();
  close();
});
