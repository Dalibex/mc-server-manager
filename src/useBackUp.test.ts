import { expect, test, vi } from "vitest";
import { shallowRef } from "vue";
import * as api from "./api";
import { useBackUp } from "./useBackUp";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const running = { state: "running", control: "console", work: null } as api.ServerState;
const stopped = { ...running, state: "stopped", reason: null, control: "none" } as api.ServerState;

function open(first: api.ServerState, data: string | null = "/one") {
  const state = shallowRef(first);
  const isBusy = shallowRef(false);
  const error = shallowRef<string | null>(null);
  const onSent = vi.fn();
  const backUp = useBackUp({
    server: () => ({ path: "/one", data }) as api.Server,
    state: () => state.value,
    isBusy: () => isBusy.value,
    error,
    explain: (reason) => `because ${String(reason)}`,
    onSent,
  });
  return { state, isBusy, error, onSent, backUp };
}

test("says when a backup is possible, and why not", () => {
  const answer = (state: api.ServerState, data?: string | null) => {
    const { backUp } = open(state, data);
    return [backUp.canBackUp, backUp.whyNot];
  };
  expect(answer(running)).toEqual([true, null]);
  expect(answer({ ...running, control: "rcon" })).toEqual([true, null]);
  expect(answer(stopped)).toEqual([true, null]);
  expect(answer({ ...running, control: "none" })).toEqual([false, "backups.noCommands"]);
  expect(answer({ ...running, state: "starting" })).toEqual([false, "backups.notNow"]);
  const hidden = { ...stopped, state: "unknown", reason: { code: "hiddenJava" } } as const;
  expect(answer(hidden)).toEqual([false, "reason.hiddenJava"]);
  expect(answer(stopped, null)[0]).toBe(false);
  // The window shows the work, so it needs no reason
  expect(answer({ ...running, work: { kind: "backup", stage: null, percent: 0 } })).toEqual([
    false,
    null,
  ]);
  const other = open(running);
  other.isBusy.value = true;
  expect([other.backUp.canBackUp, other.backUp.whyNot]).toEqual([false, null]);
});

test("asks first, and does not begin twice", async () => {
  let end = () => {};
  const start = vi
    .spyOn(api, "backUp")
    .mockImplementation(() => new Promise((resolve) => (end = resolve)));
  const { backUp, onSent } = open(running);
  backUp.ask();
  expect([backUp.isAsking, start.mock.calls.length]).toEqual([true, 0]);
  const sent = backUp.send();
  expect([backUp.isAsking, backUp.isSending, backUp.canBackUp]).toEqual([false, true, false]);
  void backUp.send();
  backUp.ask();
  expect([backUp.isAsking, start.mock.calls.length]).toEqual([false, 1]);
  expect(onSent).not.toHaveBeenCalled();
  end();
  await sent;
  expect(onSent).toHaveBeenCalledTimes(1);
  expect(backUp.isSending).toBe(false);
});

test("tells why a backup could not begin, until the next try", async () => {
  const start = vi.spyOn(api, "backUp").mockRejectedValueOnce("the disk");
  const { backUp, error, onSent } = open(running);
  await backUp.send();
  expect(error.value).toBe("because the disk");
  expect([onSent.mock.calls.length, backUp.canBackUp]).toEqual([0, true]);
  start.mockResolvedValueOnce();
  await backUp.send();
  expect(error.value).toBeNull();
});

test("the question stays when the server closes, and a yes does nothing then", async () => {
  const start = vi.spyOn(api, "backUp").mockResolvedValue();
  start.mockClear();
  const { backUp, state } = open(running);
  backUp.ask();
  state.value = { ...stopped, state: "stopping" } as api.ServerState;
  expect([backUp.isAsking, backUp.canBackUp, backUp.whyNot]).toEqual([
    true,
    false,
    "backups.notNow",
  ]);
  await backUp.send();
  expect(start).not.toHaveBeenCalled();
  state.value = stopped;
  await backUp.send();
  expect(start).toHaveBeenCalledTimes(1);
});
