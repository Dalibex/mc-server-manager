import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";
import { useCopy } from "./useCopy";

const write = vi.fn<(text: string) => Promise<void>>();
/** What the old way of the browser copies. */
let box = { value: "", select: vi.fn(), remove: vi.fn(), style: {} };
const execCommand = vi.fn<(command: string) => boolean>();
beforeEach(() => {
  vi.useFakeTimers();
  write.mockResolvedValue();
  execCommand.mockReturnValue(true);
  box = { value: "", select: vi.fn(), remove: vi.fn(), style: {} };
  vi.stubGlobal("navigator", { clipboard: { writeText: write } });
  vi.stubGlobal("document", {
    activeElement: null,
    body: { append: vi.fn() },
    createElement: () => box,
    execCommand,
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

const open = () => effectScope().run(useCopy)!;

test("says for a moment that the text is copied", async () => {
  const { copy, result } = open();
  await copy("192.168.1.20");
  expect(write).toHaveBeenCalledWith("192.168.1.20");
  expect(execCommand).not.toHaveBeenCalled();
  expect(result.value).toBe("copied");
  vi.advanceTimersByTime(1500);
  // Another press starts the time again
  await copy("192.168.1.20");
  vi.advanceTimersByTime(1500);
  expect(result.value).toBe("copied");
  vi.advanceTimersByTime(1500);
  expect(result.value).toBe("idle");
});

test("uses the old way without the modern clipboard", async () => {
  vi.stubGlobal("navigator", {});
  const { copy, result } = open();
  await copy("192.168.1.20");
  expect(box.value).toBe("192.168.1.20");
  expect(execCommand).toHaveBeenCalledWith("copy");
  expect(box.remove).toHaveBeenCalled();
  expect(result.value).toBe("copied");
});

test("says that it could not copy until the next try", async () => {
  write.mockRejectedValueOnce(new Error("denied"));
  execCommand.mockReturnValue(false);
  const { copy, result } = open();
  await copy("192.168.1.20");
  expect(box.remove).toHaveBeenCalled();
  vi.advanceTimersByTime(60_000);
  expect(result.value).toBe("failed");
  await copy("192.168.1.20");
  expect(result.value).toBe("copied");
});
