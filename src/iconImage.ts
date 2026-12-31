import { ICON_SIZE, type Crop } from "./crop";

/** Paints a picture of the size that the game shows, and returns its PNG file. */
export async function drawIcon(
  paint: (context: CanvasRenderingContext2D) => void,
): Promise<Uint8Array> {
  const canvas = document.createElement("canvas");
  canvas.width = ICON_SIZE;
  canvas.height = ICON_SIZE;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("the image could not be drawn");
  context.imageSmoothingQuality = "high";
  paint(context);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("the image could not be written");
  return new Uint8Array(await blob.arrayBuffer());
}

/** Makes the picture from a part of an image of the user. */
export const iconFromCrop = (image: ImageBitmap, { x, y, size }: Crop) =>
  drawIcon((context) => {
    // Pixel art keeps its edges when it grows
    context.imageSmoothingEnabled = size > ICON_SIZE;
    context.drawImage(image, x, y, size, size, 0, 0, ICON_SIZE, ICON_SIZE);
  });

/** Makes the picture from one of the images of the app, which are square. */
export async function iconFromUrl(url: string): Promise<Uint8Array> {
  const image = new Image();
  image.src = url;
  await image.decode();
  // Without a crop: an SVG with no size of its own says 150, but the canvas crops it at another size
  return drawIcon((context) => context.drawImage(image, 0, 0, ICON_SIZE, ICON_SIZE));
}
