import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, shallowRef } from "vue";
import * as api from "./api";
import type { Server, ServerState } from "./api";
import { useLastTimes } from "./useLastTimes";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const server = (path: string, data: string | null = path) => ({ path, data }) as Server;
const state = (name: string, work: unknown = null) =>
  ({ state: name, reason: null, work }) as ServerState;
const backup = (modified: number) => ({ modified }) as api.Backup;

const scope = effectScope();
afterEach(() => vi.restoreAllMocks());
beforeEach(() => {
  vi.spyOn(api, "worldTimes").mockResolvedValue({ total: 1, saved: 50, lastLine: 60 });
  vi.spyOn(api, "listBackups").mockResolvedValue([backup(10), backup(30), backup(20)]);
});

function open(servers: Server[], first: Record<string, ServerState>) {
  const list = shallowRef(servers);
  const states = shallowRef<ReadonlyMap<string, ServerState>>(new Map(Object.entries(first)));
  const times = scope.run(() =>
    useLastTimes(
      () => list.value,
      () => states.value,
    ),
  )!;
  const change = async (next: Record<string, ServerState>) => {
    states.value = new Map(Object.entries(next));
    await new Promise((resolve) => setTimeout(resolve));
  };
  return { list, times, change };
}

test("says when a stopped server closed and its newest backup", async () => {
  const { times, change } = open([server("a"), server("b")], {});
  await change({ a: state("stopped"), b: state("running") });
  expect(times.value.get("a")).toEqual({ closed: 60_000, backup: 30_000 });
  expect(times.value.has("b")).toBe(false);
});

test("looks again only when something can have changed", async () => {
  const { list, change } = open([server("a")], { a: state("stopped") });
  await change({ a: state("stopped") });
  await change({ a: state("stopped") });
  expect(api.listBackups).toHaveBeenCalledTimes(1);
  await change({ a: state("stopped", { kind: "backup" }) });
  await change({ a: state("stopped") });
  expect(api.listBackups).toHaveBeenCalledTimes(2);
  await change({ a: state("running") });
  await change({ a: state("stopped") });
  expect(api.listBackups).toHaveBeenCalledTimes(3);
  // The user refreshed the list
  list.value = [server("a")];
  await change({ a: state("stopped") });
  expect(api.listBackups).toHaveBeenCalledTimes(4);
});

test("looks again when the app finds out that a server is stopped", async () => {
  const hidden = { ...state("unknown"), reason: { code: "hiddenJava" } } as ServerState;
  const { times, change } = open([server("a")], {});
  await change({ a: hidden });
  expect(times.value.get("a")?.closed).toBeNull();
  await change({ a: state("stopped") });
  expect(times.value.get("a")?.closed).toBe(60_000);
});

test("an error is not the same as no backups", async () => {
  vi.mocked(api.listBackups).mockImplementation(async ({ path }) => {
    if (path === "locked") throw "code:denied";
    return [];
  });
  const { times, change } = open([server("locked"), server("volume", null)], {});
  await change({ locked: state("stopped"), volume: state("stopped") });
  expect(times.value.get("locked")).toEqual({ closed: 60_000, backup: null });
  expect(times.value.get("volume")).toEqual({ closed: null, backup: "none" });
});
