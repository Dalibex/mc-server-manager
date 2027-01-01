import { beforeEach, expect, test, vi } from "vitest";
import { nextTick, shallowRef } from "vue";
import * as api from "./api";
import { useStart } from "./useStart";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", () => ({
  useI18n: () => ({
    t: (key: string, { name, reason }: { name: string; reason?: string }) =>
      [`${key} ${name}`, reason].filter(Boolean).join(": "),
  }),
}));

const server = (name: string): api.Server => ({
  name,
  path: `/servers/${name}`,
  runtime: "native",
  loader: "vanilla",
  minecraftVersion: "1.20.1",
  port: 25565,
  container: null,
  service: null,
  data: `/servers/${name}`,
  problem: null,
  log4shell: "none",
});
const one = server("one");
const two = server("two");
const quiet = {
  players: null,
  usage: null,
  delays: null,
  visits: [],
  savingIsOff: false,
  error: null,
  work: null,
  result: null,
  willStart: false,
  recovered: null,
};
const running: api.ServerState = {
  state: "running",
  port: 25565,
  control: "console",
  ...quiet,
};
const stopping: api.ServerState = { ...running, state: "stopping", reason: null };
const stopped: api.ServerState = {
  state: "stopped",
  reason: null,
  port: null,
  control: "none",
  ...quiet,
};
const portInUse: api.StartProblem = {
  kind: "portInUse",
  port: 25565,
  server: one.path,
  control: "console",
  freePort: 25566,
};

const start = vi.spyOn(api, "startServer");
const stop = vi.spyOn(api, "stopServer");

function setUp() {
  const states = shallowRef(new Map([[one.path, running]]));
  const servers = shallowRef([one, two]);
  const starting = useStart({ servers, states, refresh: () => {} });
  const setState = async (state: api.ServerState) => {
    states.value = new Map([[one.path, state]]);
    await nextTick();
  };
  return { starting, servers, setState };
}

beforeEach(() => {
  start.mockReset().mockResolvedValue(null);
  stop.mockReset().mockResolvedValue();
});

test("waits until the other server closes, and starts once", async () => {
  const { starting, setState } = setUp();
  start.mockResolvedValueOnce(portInUse);
  await starting.start(two);
  expect(starting.blocked.value?.problem).toEqual(portInUse);

  await starting.stopOtherAndStart();
  expect(stop).toHaveBeenCalledWith(one);
  await setState(stopping);
  expect(start).toHaveBeenCalledTimes(1);

  await setState(stopped);
  await setState({ ...stopped });
  expect(start).toHaveBeenCalledTimes(2);
  expect(start).toHaveBeenLastCalledWith(two, [one, two], {});
  expect(starting.waiting.value.size).toBe(0);
});

test("a cancelled start does not happen when the other server closes", async () => {
  const { starting, setState } = setUp();
  start.mockResolvedValueOnce(portInUse);
  await starting.start(two);
  await starting.stopOtherAndStart();
  starting.stopWaiting(two);
  await setState(stopped);
  expect(start).toHaveBeenCalledTimes(1);
});

test("keeps the earlier choices when it tries again", async () => {
  const { starting } = setUp();
  start.mockResolvedValueOnce(portInUse);
  start.mockResolvedValueOnce({ kind: "lowMemory", neededMb: 2, freeMb: 1 });
  await starting.start(two);
  starting.retry({ port: 25566 });
  await vi.waitFor(() => expect(starting.blocked.value?.problem.kind).toBe("lowMemory"));
  starting.retry({ allowLowMemory: true });
  await vi.waitFor(() => expect(start).toHaveBeenCalledTimes(3));
  expect(start.mock.lastCall?.[2]).toEqual({ port: 25566, allowLowMemory: true });
});

test("an answer of the user is no longer a retry of the app", async () => {
  const { starting } = setUp();
  start.mockResolvedValueOnce(portInUse);
  await starting.start(two, { allowLowMemory: true, isRetry: true });
  expect(start.mock.lastCall?.[2]).toEqual({ allowLowMemory: true, isRetry: true });
  starting.retry({ port: 25566 });
  await vi.waitFor(() => expect(start).toHaveBeenCalledTimes(2));
  expect(start.mock.lastCall?.[2]).toEqual({ allowLowMemory: true, port: 25566 });
});

test("shows why it could not stop the other server, and does not wait", async () => {
  const { starting } = setUp();
  start.mockResolvedValueOnce(portInUse);
  stop.mockRejectedValueOnce("permission denied");
  await starting.start(two);
  await starting.stopOtherAndStart();
  expect(starting.failures.value.get(two.path)).toBe("start.otherFailed one: permission denied");
  expect(starting.waiting.value.size).toBe(0);
  expect(starting.busy.value).toBe(false);
});

test("starts a server again after it closes, in the same port", async () => {
  const { starting, setState } = setUp();
  await setState({ ...running, port: 25570 });
  await starting.restart(one);
  expect(stop).toHaveBeenCalledWith(one);
  await setState({ ...stopping, port: 25570 });
  expect(start).not.toHaveBeenCalled();
  await setState(stopped);
  expect(start).toHaveBeenCalledExactlyOnceWith(one, [one, two], {
    port: 25570,
    allowLowMemory: true,
  });
});

test("a restart lasts until the states know that the server starts again", async () => {
  const { starting, setState } = setUp();
  const isRestarting = () => starting.restarting.value.has(one.path);
  await starting.restart(one);
  expect(isRestarting()).toBe(true);
  await setState(stopping);
  // The core takes some time to answer, and meanwhile the server is off
  let answer = (_: null) => {};
  start.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
  await setState(stopped);
  await setState({ ...stopped });
  expect(isRestarting()).toBe(true);
  answer(null);
  await new Promise((resolve) => setTimeout(resolve));
  expect(isRestarting()).toBe(true);
  await setState({ ...running, state: "starting" });
  expect(isRestarting()).toBe(false);
});

test("a restart ends also if the server is not in the list any more", async () => {
  const { starting, servers, setState } = setUp();
  await starting.restart(one);
  await setState(stopped);
  await new Promise((resolve) => setTimeout(resolve));
  servers.value = [two];
  await setState(running);
  expect(starting.restarting.value.size).toBe(0);
});

test("a restart ends if the user cancels it or the server cannot stop", async () => {
  const { starting } = setUp();
  await starting.restart(one);
  starting.stopWaiting(one);
  expect(starting.restarting.value.size).toBe(0);
  stop.mockRejectedValueOnce("code:denied");
  await starting.restart(one);
  expect(starting.restarting.value.size).toBe(0);
  expect(starting.failures.value.get(one.path)).toBe("code:denied");
});

test("the user can also cancel a start that belongs to the core", async () => {
  const { starting, setState } = setUp();
  starting.stopWaiting(one);
  expect(stop).not.toHaveBeenCalled();
  // A task restarts it, or it has closed by itself
  await setState({ ...stopped, willStart: true });
  starting.stopWaiting(one);
  expect(stop).toHaveBeenCalledExactlyOnceWith(one);
});

test("a restart continues when the user starts another server or closes its question", async () => {
  const { starting, setState } = setUp();
  await starting.restart(one);
  start.mockResolvedValueOnce(portInUse);
  await starting.start(two);
  starting.cancel();
  expect(start).toHaveBeenCalledTimes(1);
  await setState(stopped);
  expect(start).toHaveBeenCalledTimes(2);
  expect(start.mock.lastCall?.[0]).toBe(one);
});

test("does not wait for a server that Docker could not stop", async () => {
  const { starting, setState } = setUp();
  await starting.restart(one);
  await setState({ ...running, error: "it failed" });
  expect(starting.waiting.value.size).toBe(0);
  // The state of the same server already says it
  expect(starting.failures.value.size).toBe(0);
});

test("a start that waits says which server Docker could not stop", async () => {
  const { starting, setState } = setUp();
  start.mockResolvedValueOnce(portInUse);
  await starting.start(two);
  await starting.stopOtherAndStart();
  await setState({ ...running, error: "it failed" });
  expect(starting.waiting.value.size).toBe(0);
  expect([...starting.failures.value]).toEqual([[two.path, "start.otherNotStopped one"]]);
});

test("forgets what a server that is gone had to solve", async () => {
  const { starting, servers, setState } = setUp();
  start.mockResolvedValueOnce(portInUse).mockRejectedValueOnce("code:denied");
  await starting.start(two);
  await starting.stopOtherAndStart();
  expect([...starting.waiting.value.keys()]).toEqual([two.path]);
  await starting.start(one);
  start.mockResolvedValueOnce({ kind: "needsEula" });
  await starting.start(server("three"));
  expect(starting.failures.value.size).toBe(1);
  start.mockClear();

  servers.value = [server("one")];
  await nextTick();
  expect([starting.waiting.value.size, starting.blocked.value]).toEqual([0, null]);
  expect(starting.failures.value.get(one.path)).toBe("code:denied");
  servers.value = [];
  await nextTick();
  expect(starting.failures.value.size).toBe(0);
  // Nobody starts the one that waited
  await setState(stopped);
  expect(start).not.toHaveBeenCalled();
});

test("counts each new problem, and forgets the failure that the user has read", async () => {
  const { starting } = setUp();
  start.mockResolvedValueOnce({ kind: "needsEula" });
  await starting.start(two);
  start.mockRejectedValue("code:denied");
  await starting.start(one);
  await starting.start(one);
  expect(starting.problemCount.value).toBe(3);
  starting.forgetFailure(one);
  expect([starting.failures.value.size, starting.problemCount.value]).toEqual([0, 3]);
});

test("a server that starts does not take the question or the error of another one", async () => {
  const { starting, setState } = setUp();
  await starting.restart(one);
  start.mockResolvedValueOnce({ kind: "needsEula" });
  await starting.start(two);
  expect(starting.blocked.value?.server).toBe(two);
  await setState(stopped);
  await vi.waitFor(() => expect(start).toHaveBeenCalledTimes(2));
  expect(starting.blocked.value?.server).toBe(two);

  start.mockRejectedValueOnce("code:denied");
  starting.cancel();
  await starting.start(two);
  await starting.start(one);
  expect(starting.failures.value.get(two.path)).toBe("code:denied");
});

test("two starts that need an answer wait for each other", async () => {
  const { starting } = setUp();
  start.mockResolvedValue({ kind: "needsEula" });
  const both = Promise.all([starting.start(one), starting.start(two)]);
  expect(starting.busy.value).toBe(true);
  await both;
  expect(starting.busy.value).toBe(false);
  expect(starting.blocked.value?.server).toBe(one);
  starting.cancel();
  expect(starting.blocked.value?.server).toBe(two);
  starting.cancel();
  expect(starting.blocked.value).toBeNull();
});
