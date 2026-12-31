import { expect, test } from "vitest";
import { BANNER, cropOf, ICON, isPixelArt, moveCrop, needsFrame, zoomCrop } from "./crop";

const photo = { width: 1920, height: 1080 };

test("starts with the square in the middle of an image", () => {
  expect(cropOf(photo, ICON)).toEqual({ x: 420, y: 0, width: 1080, height: 1080 });
  expect(cropOf({ width: 100, height: 300 }, ICON)).toEqual({ x: 0, y: 100, width: 100, height: 100 });
});

test("only an image that is larger or not square needs a frame", () => {
  expect(needsFrame({ width: 64, height: 64 }, ICON)).toBe(false);
  expect(needsFrame({ width: 32, height: 32 }, ICON)).toBe(false);
  expect(needsFrame({ width: 65, height: 65 }, ICON)).toBe(true);
  expect(needsFrame({ width: 32, height: 16 }, ICON)).toBe(true);
});

test("the frame never leaves the image", () => {
  const start = cropOf(photo, ICON);
  expect(moveCrop(photo, start, -9999, 50)).toEqual({ x: 0, y: 0, width: 1080, height: 1080 });
  expect(moveCrop(photo, start, 9999, 0)).toEqual({ x: 840, y: 0, width: 1080, height: 1080 });
});

test("zooms around the middle of the frame, with limits", () => {
  const near = zoomCrop(photo, ICON, cropOf(photo, ICON), 540);
  expect(near).toEqual({ x: 690, y: 270, width: 540, height: 540 });
  // In a corner, the frame goes back inside the image when it grows
  const corner = { x: 0, y: 0, width: 540, height: 540 };
  expect(zoomCrop(photo, ICON, corner, 1080)).toEqual({ x: 0, y: 0, width: 1080, height: 1080 });
  expect(zoomCrop(photo, ICON, near, 99999).width).toBe(1080);
  expect(zoomCrop(photo, ICON, near, 1).width).toBe(64);
  // A small image can still go down to a few pixels
  const small = { width: 40, height: 20 };
  expect(zoomCrop(small, ICON, cropOf(small, ICON), 1).width).toBe(8);
});

test("a banner takes a wide part of any image", () => {
  const view = { width: 1024, height: 1024 };
  expect(cropOf(view, BANNER)).toEqual({ x: 0, y: 256, width: 1024, height: 512 });
  // An image that is even wider loses its sides
  const strip = { width: 4000, height: 512 };
  expect(cropOf(strip, BANNER)).toEqual({ x: 1488, y: 0, width: 1024, height: 512 });
  expect(needsFrame(view, BANNER)).toBe(true);
  expect(needsFrame({ width: 1024, height: 512 }, BANNER)).toBe(false);
  const near = zoomCrop(view, BANNER, cropOf(view, BANNER), 512);
  expect(near).toEqual({ x: 256, y: 384, width: 512, height: 256 });
});

test("only a picture with few pixels keeps its edges when it grows", () => {
  expect(isPixelArt(cropOf({ width: 16, height: 16 }, ICON), ICON)).toBe(true);
  expect(isPixelArt(cropOf({ width: 100, height: 100 }, ICON), ICON)).toBe(false);
  expect(isPixelArt(cropOf({ width: 128, height: 64 }, BANNER), BANNER)).toBe(true);
  expect(isPixelArt(cropOf({ width: 854, height: 480 }, BANNER), BANNER)).toBe(false);
});
