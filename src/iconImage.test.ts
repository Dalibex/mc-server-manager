import { expect, test } from "vitest";
import { cropOf } from "./iconImage";

test("takes the square in the middle of an image", () => {
  expect(cropOf(1920, 1080)).toEqual({ x: 420, y: 0, size: 1080 });
  expect(cropOf(100, 300)).toEqual({ x: 0, y: 100, size: 100 });
  expect(cropOf(64, 64)).toEqual({ x: 0, y: 0, size: 64 });
});
