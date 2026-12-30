import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { startPolling } from "./polling";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

const pass = (time: number) => vi.advanceTimersByTimeAsync(time);

test("repeats the task, but not while the window is hidden", async () => {
  let visible = true;
  const task = vi.fn(async () => {});
  const polling = startPolling({ task, pause: 2000, isVisible: async () => visible });
  await pass(0);
  expect(task).toHaveBeenCalledTimes(1);
  await pass(2000);
  expect(task).toHaveBeenCalledTimes(2);

  visible = false;
  await pass(20_000);
  expect(task).toHaveBeenCalledTimes(2);

  visible = true;
  polling.now();
  await pass(0);
  expect(task).toHaveBeenCalledTimes(3);

  polling.stop();
  await pass(20_000);
  expect(task).toHaveBeenCalledTimes(3);
});

test("a slow task never runs twice at the same time", async () => {
  let running = 0;
  let most = 0;
  const task = vi.fn(async () => {
    most = Math.max(most, ++running);
    await new Promise((resolve) => setTimeout(resolve, 5000));
    running--;
  });
  const polling = startPolling({ task, pause: 2000, isVisible: async () => true });
  await pass(100);
  polling.now();
  polling.now();
  await pass(5000);
  expect(task).toHaveBeenCalledTimes(2);
  expect(most).toBe(1);
  polling.stop();
});

test("continues after a failure", async () => {
  const task = vi.fn(async () => {
    throw new Error("failed");
  });
  const polling = startPolling({ task, pause: 2000, isVisible: async () => true });
  await pass(2000);
  expect(task).toHaveBeenCalledTimes(2);
  polling.stop();
});
