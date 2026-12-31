import { afterEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";
import * as api from "./api";
import { useUpdate } from "./useUpdate";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
afterEach(() => vi.restoreAllMocks());

const wait = () => new Promise((resolve) => setTimeout(resolve));
const status = (next: string | null, failure: string | null = null) => ({
  current: "0.3.0",
  next,
  isInstalling: false,
  failure,
});

function open() {
  let change = () => {};
  const stop = vi.fn();
  vi.spyOn(api, "onUpdateChange").mockImplementation(async (look) => {
    change = look;
    return stop;
  });
  const scope = effectScope();
  const update = scope.run(useUpdate)!;
  return { ...update, change: () => change(), scope, stop };
}

test("shows a version that arrives while the app is open", async () => {
  const ask = vi.spyOn(api, "updateStatus").mockResolvedValue(status(null));
  const { status: now, change, scope, stop } = open();
  await wait();
  expect(now.value).toEqual(status(null));
  ask.mockResolvedValue(status("0.4.0"));
  change();
  await wait();
  expect(now.value?.next).toBe("0.4.0");
  scope.stop();
  await wait();
  expect(stop).toHaveBeenCalled();
});

test("a slow answer does not hide a newer one", async () => {
  let answer = (_: api.UpdateStatus) => {};
  const slow = new Promise<api.UpdateStatus>((resolve) => (answer = resolve));
  vi.spyOn(api, "updateStatus").mockReturnValueOnce(slow).mockResolvedValue(status("0.4.0"));
  const { status: now, change } = open();
  change();
  await wait();
  answer(status(null));
  await wait();
  expect(now.value?.next).toBe("0.4.0");
});

test("says why it could not install, until the next try", async () => {
  vi.spyOn(api, "updateStatus").mockResolvedValue(status("0.4.0"));
  const install = vi.spyOn(api, "installUpdate").mockRejectedValueOnce("code:busy");
  const update = open();
  await wait();
  await update.install();
  expect(update.failure.value).toEqual({ error: "code:busy" });
  install.mockResolvedValue();
  await update.install();
  expect(update.failure.value).toBeNull();
});

test("an error goes away with its version", async () => {
  const ask = vi.spyOn(api, "updateStatus").mockResolvedValue(status("0.4.0"));
  vi.spyOn(api, "installUpdate").mockRejectedValue("code:busy");
  const { failure, install, change } = open();
  await wait();
  await install();
  change();
  await wait();
  expect(failure.value).toEqual({ error: "code:busy" });
  ask.mockResolvedValue(status("0.4.1"));
  change();
  await wait();
  expect(failure.value).toBeNull();
});

test("says why the app could not install it alone", async () => {
  vi.spyOn(api, "updateStatus").mockResolvedValue(status("0.4.0", "blocked by the system"));
  const { failure } = open();
  await wait();
  expect(failure.value).toEqual({ error: "blocked by the system" });
});

test("a double click installs once", async () => {
  vi.spyOn(api, "updateStatus").mockResolvedValue(status("0.4.0"));
  let end = () => {};
  const slow = new Promise<void>((resolve) => (end = resolve));
  const install = vi.spyOn(api, "installUpdate").mockReturnValue(slow);
  const update = open();
  await wait();
  void update.install();
  void update.install();
  expect(install).toHaveBeenCalledTimes(1);
  end();
  await wait();
  void update.install();
  expect(install).toHaveBeenCalledTimes(2);
});
