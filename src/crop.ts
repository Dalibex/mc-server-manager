/** The game only shows a picture of this size. */
export const ICON_SIZE = 64;
/** A closer look has nothing to show. */
const SMALLEST = 8;

/** A size in pixels. `ImageBitmap` has this shape. */
export interface Size {
  readonly width: number;
  readonly height: number;
}

/** A square of an image, in its pixels. */
export interface Crop {
  readonly x: number;
  readonly y: number;
  readonly size: number;
}

const between = (value: number, min: number, max: number) => Math.max(min, Math.min(value, max));

/** The largest square in the middle of an image. */
export function cropOf({ width, height }: Size): Crop {
  const size = Math.min(width, height);
  return { x: (width - size) / 2, y: (height - size) / 2, size };
}

export const needsFrame = ({ width, height }: Size) => width !== height || width > ICON_SIZE;

/** The sizes that the square can have. */
export function cropLimits(image: Size) {
  const max = Math.min(image.width, image.height);
  return { min: Math.min(max > ICON_SIZE ? ICON_SIZE : SMALLEST, max), max };
}

function inside(image: Size, { x, y, size }: Crop): Crop {
  return {
    x: between(x, 0, image.width - size),
    y: between(y, 0, image.height - size),
    size,
  };
}

export const moveCrop = (image: Size, crop: Crop, right: number, down: number) =>
  inside(image, { ...crop, x: crop.x + right, y: crop.y + down });

/** Changes the size around the middle of the square. */
export function zoomCrop(image: Size, crop: Crop, wanted: number): Crop {
  const { min, max } = cropLimits(image);
  const size = between(wanted, min, max);
  const shift = (crop.size - size) / 2;
  return inside(image, { x: crop.x + shift, y: crop.y + shift, size });
}
