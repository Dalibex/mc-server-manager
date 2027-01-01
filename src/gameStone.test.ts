import { beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import type { Accent } from "./api";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
beforeEach(() => {
  vi.resetModules();
  invoke.mockReset();
});
const settle = () => new Promise((resolve) => setTimeout(resolve));
const png = (...bytes: number[]) => new Uint8Array(bytes).buffer;

async function open(first: Accent) {
  const { useGameStone } = await import("./gameStone");
  const accent = shallowRef(first);
  const use = () => effectScope().run(() => useGameStone(() => accent.value))!;
  const picture = use();
  await settle();
  return { accent, picture, use };
}

test("asks for each stone once, and a second bar has it at once", async () => {
  invoke.mockResolvedValueOnce(png(1, 2)).mockResolvedValueOnce(png(3));
  const { accent, picture, use } = await open("amethyst");
  expect(picture.value).toBe("data:image/png;base64,AQI=");
  expect(use().value).toBe(picture.value);
  accent.value = "diamond";
  await nextTick();
  await settle();
  expect(picture.value).toBe("data:image/png;base64,Aw==");
  accent.value = "amethyst";
  await nextTick();
  expect(picture.value).toBe("data:image/png;base64,AQI=");
  expect(invoke.mock.calls.map(([, args]) => args.stone)).toEqual(["amethyst", "diamond"]);
});

test("without the game there is no picture, and no error", async () => {
  invoke.mockResolvedValueOnce(png());
  expect((await open("amethyst")).picture.value).toBeNull();
  vi.resetModules();
  invoke.mockRejectedValueOnce("code:denied");
  expect((await open("copper")).picture.value).toBeNull();
});
