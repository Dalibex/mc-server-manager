import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";
import * as api from "./api";
import { useTasks } from "./useTasks";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", async (original) => ({
  ...(await original<typeof import("vue-i18n")>()),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const planOf = (times: number): api.ServerTasks => ({
  tasks: [],
  unknown: 0,
  startAgain: { isOn: true, times },
  hasGivenUp: false,
  backups: { everyMinutes: null, keep: 10 },
});

/** An answer that arrives after some milliseconds. */
const later = async <T>(value: T, ms: number) => {
  await new Promise((resolve) => setTimeout(resolve, ms));
  return value;
};

function open() {
  const scope = effectScope();
  const tasks = scope.run(() => useTasks({ path: "one" } as api.Server))!;
  return { ...tasks, times: () => tasks.plan.value?.startAgain.times, close: () => scope.stop() };
}

test("an old answer does not undo a change of the user", async () => {
  vi.spyOn(api, "serverTasks").mockImplementation(() => later(planOf(1), 100));
  vi.spyOn(api, "saveStartAgain").mockImplementation((_, { times }) => later(planOf(times), 20));
  const { saveStartAgain, times, close } = open();
  await vi.advanceTimersByTimeAsync(50);
  const saving = saveStartAgain({ isOn: true, times: 4 });
  await vi.advanceTimersByTimeAsync(20);
  expect(await saving).toBe(true);
  expect(times()).toBe(4);
  await vi.advanceTimersByTimeAsync(100);
  expect(times()).toBe(4);
  // The next look is a new one
  await vi.advanceTimersByTimeAsync(6000);
  expect(times()).toBe(1);
  close();
});

test("two quick changes arrive in their order", async () => {
  vi.spyOn(api, "serverTasks").mockResolvedValue(planOf(1));
  const delays = [80, 10];
  vi.spyOn(api, "saveStartAgain").mockImplementation((_, { times }) =>
    later(planOf(times), delays.shift() ?? 0),
  );
  const { saveStartAgain, times, close } = open();
  void saveStartAgain({ isOn: true, times: 2 });
  void saveStartAgain({ isOn: true, times: 3 });
  await vi.advanceTimersByTimeAsync(100);
  expect(times()).toBe(3);
  close();
});

test("the reason of a change that failed stays until the next one", async () => {
  const look = vi.spyOn(api, "serverTasks").mockRejectedValueOnce("damaged");
  look.mockResolvedValue(planOf(1));
  vi.spyOn(api, "deleteTask").mockRejectedValueOnce("code:denied").mockResolvedValue(planOf(1));
  const { remove, error, times, close } = open();
  await vi.advanceTimersByTimeAsync(0);
  expect([times(), error.value]).toEqual([undefined, "damaged"]);
  await vi.advanceTimersByTimeAsync(5000);
  expect([times(), error.value]).toEqual([1, null]);

  expect(await remove("a")).toBe(false);
  await vi.advanceTimersByTimeAsync(10_000);
  expect(error.value).toBe("errors.denied");
  expect(await remove("a")).toBe(true);
  expect(error.value).toBeNull();
  close();
});
