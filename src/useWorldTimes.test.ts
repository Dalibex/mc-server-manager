import { expect, test, vi } from "vitest";
import type { ServerState } from "./api";
import { sinceSave, timesNow } from "./useWorldTimes";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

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
