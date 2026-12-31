import { expect, test } from "vitest";
import { cropOf, moveCrop, needsFrame, zoomCrop } from "./crop";

const photo = { width: 1920, height: 1080 };

test("starts with the square in the middle of an image", () => {
  expect(cropOf(photo)).toEqual({ x: 420, y: 0, size: 1080 });
  expect(cropOf({ width: 100, height: 300 })).toEqual({ x: 0, y: 100, size: 100 });
});

test("only an image that is larger or not square needs a frame", () => {
  expect(needsFrame({ width: 64, height: 64 })).toBe(false);
  expect(needsFrame({ width: 32, height: 32 })).toBe(false);
  expect(needsFrame({ width: 65, height: 65 })).toBe(true);
  expect(needsFrame({ width: 32, height: 16 })).toBe(true);
});

test("the frame never leaves the image", () => {
  const start = cropOf(photo);
  expect(moveCrop(photo, start, -9999, 50)).toEqual({ x: 0, y: 0, size: 1080 });
  expect(moveCrop(photo, start, 9999, 0)).toEqual({ x: 840, y: 0, size: 1080 });
});

test("zooms around the middle of the frame, with limits", () => {
  const near = zoomCrop(photo, cropOf(photo), 540);
  expect(near).toEqual({ x: 690, y: 270, size: 540 });
  // In a corner, the frame goes back inside the image when it grows
  expect(zoomCrop(photo, { x: 0, y: 0, size: 540 }, 1080)).toEqual({ x: 0, y: 0, size: 1080 });
  expect(zoomCrop(photo, near, 99999).size).toBe(1080);
  expect(zoomCrop(photo, near, 1).size).toBe(64);
  // A small image can still go down to a few pixels
  expect(zoomCrop({ width: 40, height: 20 }, { x: 0, y: 0, size: 20 }, 1).size).toBe(8);
});
