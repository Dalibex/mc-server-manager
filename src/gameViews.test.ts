import { expect, test, vi } from "vitest";
import * as api from "./api";
import { loadViews, shareViews } from "./gameViews";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const VIEWS = ["one", "two", "three", "four"];

test("each server has a different landscape while there are enough", () => {
  const paths = ["a", "b", "c", "d"];
  expect(new Set(shareViews(paths, VIEWS).values()).size).toBe(4);
  const many = shareViews([...paths, "e", "f"], VIEWS);
  expect(many.size).toBe(6);
  expect(new Set(many.values()).size).toBe(4);
});

test("the order of the list does not change the landscapes", () => {
  const paths = ["survival", "mods", "skyblock"];
  const shared = shareViews(paths, VIEWS);
  expect(shareViews([...paths].reverse(), VIEWS)).toEqual(shared);
});

test("without the game there is nothing to share", () => {
  expect(shareViews(["a"], []).size).toBe(0);
});

test("asks again after an error, and only once after an answer", async () => {
  const ask = vi.spyOn(api, "gameViews").mockRejectedValueOnce("code:denied");
  expect(await loadViews()).toEqual([]);
  ask.mockResolvedValue(VIEWS);
  expect(await loadViews()).toEqual(VIEWS);
  expect(await loadViews()).toEqual(VIEWS);
  expect(ask).toHaveBeenCalledTimes(2);
});
