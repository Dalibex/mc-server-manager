import { beforeEach, expect, test, vi } from "vitest";
import type { PanelOrder } from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

beforeEach(() => vi.resetModules());

const order = (...loose: string[]): PanelOrder => ({ groups: [], loose });

/** Each call is a new start of the app. `answer` ends each save. */
async function open(answer: (panel: PanelOrder) => Promise<void>, isRead = true) {
  const { invoke } = vi.mocked(await import("@tauri-apps/api/core"));
  invoke.mockImplementation((_, args) => answer((args as { panel: PanelOrder }).panel));
  const saved = await import("./savedOrder");
  if (isRead) saved.setOrder(order());
  return saved;
}
const settled = () => new Promise((resolve) => setTimeout(resolve, 5));

test("shows a change at once, and the last one is the one that stays", async () => {
  const saved: PanelOrder[] = [];
  const { savedOrder, changeOrder } = await open(async (panel) => {
    await new Promise((resolve) => setTimeout(resolve, 1));
    saved.push(panel);
  });
  changeOrder(order("a"));
  changeOrder(order("b"));
  changeOrder(order("c"));
  expect(savedOrder.value).toEqual(order("c"));
  await settled();
  expect(saved[saved.length - 1]).toEqual(order("c"));
});

test("a change that is not saved stays on the screen, and the app says it until one is", async () => {
  let isFull = true;
  const { savedOrder, orderFailure, changeOrder } = await open(async () => {
    if (isFull) throw "disk full";
  });
  changeOrder(order("a"));
  await settled();
  expect(savedOrder.value).toEqual(order("a"));
  expect(orderFailure.value).toBe("disk full");
  isFull = false;
  changeOrder(order("b"));
  await settled();
  expect(orderFailure.value).toBeNull();
});

test("nothing is written when nothing changes", async () => {
  let saves = 0;
  const { savedOrder, setOrder, changeOrder } = await open(async () => void saves++);
  setOrder(order("a"));
  changeOrder(savedOrder.value);
  await settled();
  expect(saves).toBe(0);
});

test("a change does not write over the groups that the app could not read", async () => {
  let saves = 0;
  const { setOrder, orderFailure, changeOrder } = await open(async () => void saves++, false);
  changeOrder(order("a"));
  await settled();
  expect([saves, orderFailure.value]).toEqual([0, "code:settingsNotRead"]);
  setOrder(order("b"));
  changeOrder(order("c"));
  await settled();
  expect([saves, orderFailure.value]).toEqual([1, null]);
});
