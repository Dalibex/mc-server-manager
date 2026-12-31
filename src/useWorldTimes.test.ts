import { expect, test, vi } from "vitest";
import type { ServerState } from "./api";
import { timesNow } from "./useWorldTimes";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const state = (name: string) => ({ state: name, reason: null }) as ServerState;
const times = { total: 3600, saved: 1000, lastLine: 1060 };

test("a closed server says when it wrote its last line", () => {
  expect(timesNow(times, state("stopped"), 9e9)).toEqual({ total: 3_600_000, closed: 1_060_000 });
  const withoutLog = { ...times, lastLine: null };
  expect(timesNow(withoutLog, state("stopped"), 9e9)?.closed).toBe(1_000_000);
});

test("a running server goes on counting since the last save", () => {
  expect(timesNow(times, state("running"), 1_090_000)).toEqual({ total: 3_690_000, closed: null });
  // The clock of the container can be a bit ahead
  expect(timesNow(times, state("running"), 990_000)?.total).toBe(3_600_000);
  expect(timesNow({ ...times, saved: null }, state("running"), 9e9)?.total).toBe(3_600_000);
});

test("a server that is paused, or that has just started, does not count the clock", () => {
  const hour = 3_600_000;
  expect(timesNow(times, state("running"), 1_000_000 + 8 * hour)?.total).toBe(hour + 330_000);
  const usage = { started: 50_000 } as ServerState["usage"];
  const fresh = { ...state("running"), usage };
  expect(timesNow(times, fresh, 50_010_000)?.total).toBe(hour + 10_000);
});

test("without a state or a world there is nothing to say", () => {
  expect(timesNow(times, undefined, 9e9)?.closed).toBeNull();
  expect(timesNow(null, state("stopped"), 9e9)).toBeNull();
});
