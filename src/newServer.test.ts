import { beforeEach, expect, test, vi } from "vitest";
import * as api from "./api";
import {
  cancelNewServer,
  createNewServer,
  creation,
  creationFailure,
  failedCreations,
  forgetCreationFailure,
} from "./newServer";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const create = vi.spyOn(api, "createServer");
const cancel = vi.spyOn(api, "cancelCreation");

const plan: api.NewServerPlan = {
  name: " New ",
  version: "26.4.1",
  memoryMb: 4096,
  port: 25565,
  acceptsEula: true,
};

/** A creation that ends when the test says so. */
function slow() {
  let end = (_: string) => {};
  let fail = (_: unknown) => {};
  let tell = (_: api.Arrived) => {};
  create.mockImplementationOnce((_, onProgress) => {
    tell = onProgress;
    return new Promise<string>((resolve, reject) => {
      end = resolve;
      fail = reject;
    });
  });
  return {
    end: (path: string) => end(path),
    fail: (reason: unknown) => fail(reason),
    tell: (arrived: api.Arrived) => tell(arrived),
  };
}

beforeEach(() => {
  create.mockReset();
  cancel.mockReset().mockResolvedValue(true);
  forgetCreationFailure();
});

test("goes on without its page until the new server is in use", async () => {
  const core = slow();
  const finish = vi.fn(async () => {
    // The window must not close between the creation and the start
    expect(creation.value).not.toBeNull();
  });
  const all = createNewServer(plan, finish);
  expect(creation.value).toEqual({ name: "New", arrived: null, isCancelling: false });
  core.tell({ done: 1, size: 2 });
  expect(creation.value?.arrived).toEqual({ done: 1, size: 2 });
  core.end("/servers/New");
  await all;
  expect(finish).toHaveBeenCalledWith("/servers/New", expect.any(Function));
  expect([creation.value, creationFailure.value]).toEqual([null, null]);
  // A message can arrive after the end
  core.tell({ done: 2, size: 2 });
  expect(creation.value).toBeNull();
});

test("a second press does not create another one", async () => {
  const core = slow();
  const all = createNewServer(plan, async () => {});
  await createNewServer(plan, async () => {});
  expect(create).toHaveBeenCalledTimes(1);
  core.end("");
  await all;
});

test("says why it failed, until the next try", async () => {
  const before = failedCreations.value;
  const finish = vi.fn();
  create.mockRejectedValueOnce({ code: "diskFull" });
  await createNewServer(plan, finish);
  expect(creationFailure.value).toEqual({ reason: { code: "diskFull" } });
  expect(failedCreations.value).toBe(before + 1);
  expect(finish).not.toHaveBeenCalled();

  const core = slow();
  const all = createNewServer(plan, async () => {});
  expect(creationFailure.value).toBeNull();
  core.end("");
  await all;
});

test("a cancel is not a failure", async () => {
  const before = failedCreations.value;
  const core = slow();
  const all = createNewServer(plan, vi.fn());
  await cancelNewServer();
  expect(cancel).toHaveBeenCalled();
  expect(creation.value?.isCancelling).toBe(true);
  core.fail({ code: "cancelled" });
  await all;
  expect([creation.value, creationFailure.value, failedCreations.value]).toEqual([
    null,
    null,
    before,
  ]);
});

test("a cancel counts until the very end", async () => {
  const core = slow();
  const answers: boolean[] = [];
  const all = createNewServer(plan, async (_, isCancelled) => {
    answers.push(isCancelled());
    // The core has nothing to cancel any more
    cancel.mockResolvedValue(false);
    void cancelNewServer();
    answers.push(isCancelled());
  });
  core.end("/servers/New");
  await all;
  expect(answers).toEqual([false, true]);
});

test("asks again when the core has not begun yet", async () => {
  vi.useFakeTimers();
  const core = slow();
  const all = createNewServer(plan, vi.fn());
  cancel.mockResolvedValueOnce(false).mockResolvedValueOnce(false);
  const cancelling = cancelNewServer();
  await vi.advanceTimersByTimeAsync(1000);
  await cancelling;
  expect(cancel).toHaveBeenCalledTimes(3);
  core.fail({ code: "cancelled" });
  await all;
  await vi.advanceTimersByTimeAsync(1000);
  expect(cancel, "it is accepted").toHaveBeenCalledTimes(3);
  vi.useRealTimers();
});

test("stops asking when the creation ends alone", async () => {
  vi.useFakeTimers();
  const core = slow();
  const all = createNewServer(plan, vi.fn());
  cancel.mockResolvedValue(false);
  const cancelling = cancelNewServer();
  core.fail({ code: "noFolder" });
  await all;
  await vi.advanceTimersByTimeAsync(1000);
  await cancelling;
  const asked = cancel.mock.calls.length;
  await vi.advanceTimersByTimeAsync(1000);
  expect(cancel).toHaveBeenCalledTimes(asked);
  vi.useRealTimers();
});

test("the user can try again if the cancel fails", async () => {
  const core = slow();
  const all = createNewServer(plan, vi.fn());
  cancel.mockRejectedValueOnce("error");
  await cancelNewServer();
  expect(creation.value?.isCancelling).toBe(false);
  core.end("");
  await all;
});

test("the cancel of nothing does nothing", async () => {
  await cancelNewServer();
  expect(cancel).not.toHaveBeenCalled();
});
