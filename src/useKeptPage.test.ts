import { beforeEach, expect, test, vi } from "vitest";
import { effectScope, shallowRef } from "vue";
import * as api from "./api";
import { useKeptPage } from "./useKeptPage";
import { isWindowVisible } from "./windowVisible";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: vi.fn() }));
const show = vi.spyOn(api, "showWindow");
const keep = vi.spyOn(api, "keepPage");

beforeEach(() => {
  show.mockReset().mockResolvedValue();
  keep.mockReset().mockResolvedValue();
  vi.mocked(isWindowVisible).mockReset().mockResolvedValue(false);
});

const kept = (hasProblem: boolean, isWorking: boolean) => ({
  hasDrafts: false,
  hasProblem,
  isWorking,
  isRestarting: isWorking,
});
const settle = () => new Promise((resolve) => setTimeout(resolve));

function open() {
  const isWorking = shallowRef(false);
  const problems = shallowRef<readonly string[]>([]);
  const problemCount = shallowRef(0);
  effectScope().run(() =>
    useKeptPage({
      isWorking: () => isWorking.value,
      isRestarting: () => isWorking.value,
      hasDrafts: () => false,
      hasProblem: () => problems.value.length > 0,
      problemCount: () => problemCount.value,
    }),
  );
  const fail = (...all: string[]) => {
    problems.value = all;
    problemCount.value++;
    return settle();
  };
  return { isWorking, problems, fail };
}

test("only a new problem opens the hidden window", async () => {
  const { isWorking, fail } = open();
  await settle();
  expect(show).not.toHaveBeenCalled();
  await fail("one");
  expect(show).toHaveBeenCalledTimes(1);
  expect(keep).toHaveBeenLastCalledWith(kept(true, false));

  // The user hides the window again, and a server restarts
  isWorking.value = true;
  await settle();
  expect(show).toHaveBeenCalledTimes(1);
  expect(keep).toHaveBeenLastCalledWith(kept(true, true));

  // The same server fails again, so there are as many problems as before
  await fail("one");
  expect(show).toHaveBeenCalledTimes(2);
});

test("a problem that the user saw in the window does not open it later", async () => {
  const { isWorking, problems, fail } = open();
  vi.mocked(isWindowVisible).mockResolvedValue(true);
  await fail("one");
  vi.mocked(isWindowVisible).mockResolvedValue(false);
  isWorking.value = true;
  await settle();
  expect(show).not.toHaveBeenCalled();

  problems.value = [];
  isWorking.value = false;
  await settle();
  expect(keep).toHaveBeenLastCalledWith(kept(false, false));
});
