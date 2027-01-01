import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import { useBackups } from "./useBackups";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

const options = (everyMinutes: number | null) =>
  ({ settings: { backups: { everyMinutes, keep: 10 } } }) as api.LaunchOptions;
beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(api, "launchOptions").mockResolvedValue(options(null));
});
afterEach(() => void vi.useRealTimers());

function open() {
  const state = shallowRef({ work: null, result: null } as api.ServerState);
  const scope = effectScope();
  const { backups, areAutomatic } = scope.run(() =>
    useBackups(
      () => ({ path: "one" }) as api.Server,
      () => state.value,
    ),
  )!;
  const change = async (next: Partial<api.ServerState>) => {
    state.value = { ...state.value, ...next } as api.ServerState;
    await nextTick();
    await vi.advanceTimersByTimeAsync(0);
  };
  return { backups, areAutomatic, change, close: () => scope.stop() };
}

test("looks again when a backup ends, and sometimes for the ones of other programs", async () => {
  const list = vi.spyOn(api, "listBackups").mockResolvedValue([]);
  const { backups, change, close } = open();
  expect(backups.value).toBeUndefined();
  await vi.advanceTimersByTimeAsync(0);
  expect(backups.value).toEqual([]);

  // The state arrives every two seconds
  for (let check = 0; check < 5; check++) await change({});
  expect(list).toHaveBeenCalledTimes(1);
  await change({ work: { kind: "backup", stage: null, percent: 0 } });
  list.mockClear();
  await change({ work: null });
  expect(list).toHaveBeenCalledTimes(1);
  // A small one, between two checks
  await change({ result: { kind: "automaticBackup", error: null, time: 5 } });
  expect(list).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(61_000);
  expect(list).toHaveBeenCalledTimes(3);
  close();
});

test("an error is not the same as no backups", async () => {
  vi.spyOn(api, "listBackups").mockRejectedValue("code:denied");
  const { backups, close } = open();
  await vi.advanceTimersByTimeAsync(0);
  expect(backups.value).toBeNull();
  close();
});

test("knows whether the app creates the backups by itself", async () => {
  vi.spyOn(api, "listBackups").mockResolvedValue([]);
  const read = vi.mocked(api.launchOptions).mockResolvedValue(options(60));
  read.mockClear();
  const first = open();
  await vi.advanceTimersByTimeAsync(61_000);
  expect([first.areAutomatic.value, read.mock.calls.length]).toEqual([true, 1]);
  first.close();
  read.mockResolvedValue(options(null));
  const second = open();
  await vi.advanceTimersByTimeAsync(0);
  expect(second.areAutomatic.value).toBe(false);
  second.close();
  // Without an answer, an old backup needs attention
  read.mockRejectedValue("code:denied");
  const third = open();
  await vi.advanceTimersByTimeAsync(0);
  expect([third.areAutomatic.value, third.backups.value]).toEqual([false, []]);
  third.close();
});
