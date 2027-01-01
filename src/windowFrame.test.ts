import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";
import { useMaximized } from "./windowFrame";

const system = vi.hoisted(() => ({ isMaximized: vi.fn<() => Promise<boolean>>() }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => system }));

let page: EventTarget;
beforeEach(() => {
  page = new EventTarget();
  vi.stubGlobal("addEventListener", page.addEventListener.bind(page));
  vi.stubGlobal("removeEventListener", page.removeEventListener.bind(page));
  system.isMaximized.mockReset().mockResolvedValue(false);
});
afterEach(() => void vi.unstubAllGlobals());
const settle = () => new Promise((resolve) => setTimeout(resolve));
const resize = () => page.dispatchEvent(new Event("resize"));

test("follows a window that the system makes bigger or smaller", async () => {
  system.isMaximized.mockResolvedValue(true);
  const scope = effectScope();
  const isMaximized = scope.run(useMaximized)!;
  await settle();
  expect(isMaximized.value).toBe(true);
  system.isMaximized.mockResolvedValue(false);
  resize();
  await settle();
  expect(isMaximized.value).toBe(false);

  scope.stop();
  system.isMaximized.mockClear();
  resize();
  expect(system.isMaximized).not.toHaveBeenCalled();
});

test("a slow answer does not hide a newer one", async () => {
  let answer = (_: boolean) => {};
  system.isMaximized.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
  const isMaximized = effectScope().run(useMaximized)!;
  system.isMaximized.mockResolvedValue(true);
  resize();
  await settle();
  answer(false);
  await settle();
  expect(isMaximized.value).toBe(true);
});

test("without an answer, it offers to make the window bigger", async () => {
  system.isMaximized.mockRejectedValue("no");
  const isMaximized = effectScope().run(useMaximized)!;
  await settle();
  expect(isMaximized.value).toBe(false);
});
