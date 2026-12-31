/** A size in pixels. `ImageBitmap` has this shape. */
export interface Size {
  readonly width: number;
  readonly height: number;
}

/** The game only shows a picture of this size. */
export const ICON: Size = { width: 64, height: 64 };
/** `SIZE` in `crates/core/src/banner.rs` has the same one. */
export const BANNER: Size = { width: 1024, height: 512 };
/** A part of a small image can grow this many times. A closer look has nothing to show. */
const MOST_GROWTH = 8;

/** A part of an image, in its pixels. It has the proportions of the picture that it becomes. */
export interface Crop {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** Pixel art keeps its edges when it grows. A photo does not have so few pixels. */
export const isPixelArt = ({ width }: Crop, picture: Size) =>
  width <= Math.min(picture.width, MOST_PIXEL_ART);
const MOST_PIXEL_ART = 128;

const between = (value: number, min: number, max: number) => Math.max(min, Math.min(value, max));

const heightFor = (picture: Size, width: number) => (width * picture.height) / picture.width;

/** The largest part in the middle of an image. */
export function cropOf(image: Size, picture: Size): Crop {
  const width = cropLimits(image, picture).max;
  const height = heightFor(picture, width);
  return { x: (image.width - width) / 2, y: (image.height - height) / 2, width, height };
}

export const needsFrame = ({ width, height }: Size, picture: Size) =>
  width * picture.height !== height * picture.width || width > picture.width;

/** The widths that the part can have. */
export function cropLimits(image: Size, picture: Size) {
  const max = Math.min(image.width, (image.height * picture.width) / picture.height);
  const min = max > picture.width ? picture.width : picture.width / MOST_GROWTH;
  return { min: Math.min(min, max), max };
}

const inside = (image: Size, { x, y, width, height }: Crop): Crop => ({
  x: between(x, 0, image.width - width),
  y: between(y, 0, image.height - height),
  width,
  height,
});

export const moveCrop = (image: Size, crop: Crop, right: number, down: number) =>
  inside(image, { ...crop, x: crop.x + right, y: crop.y + down });

/** Changes the width around the middle of the part. */
export function zoomCrop(image: Size, picture: Size, crop: Crop, wanted: number): Crop {
  const { min, max } = cropLimits(image, picture);
  const width = between(wanted, min, max);
  const height = heightFor(picture, width);
  return inside(image, {
    x: crop.x + (crop.width - width) / 2,
    y: crop.y + (crop.height - height) / 2,
    width,
    height,
  });
}
