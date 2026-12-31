/** The game only shows a picture of this size. */
const SIZE = 64;

/** The largest square in the middle of an image. */
export function cropOf(width: number, height: number) {
  const size = Math.min(width, height);
  return { x: (width - size) / 2, y: (height - size) / 2, size };
}

async function draw(paint: (context: CanvasRenderingContext2D) => void): Promise<Uint8Array> {
  const canvas = document.createElement("canvas");
  canvas.width = SIZE;
  canvas.height = SIZE;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("the image could not be drawn");
  context.imageSmoothingQuality = "high";
  paint(context);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("the image could not be written");
  return new Uint8Array(await blob.arrayBuffer());
}

/** Makes the picture from a file of the user. It fails if the file is not an image. */
export async function iconFromFile(file: Blob): Promise<Uint8Array> {
  const image = await createImageBitmap(file);
  try {
    const { x, y, size } = cropOf(image.width, image.height);
    return await draw((context) => {
      // Pixel art keeps its edges when it grows
      context.imageSmoothingEnabled = size > SIZE;
      context.drawImage(image, x, y, size, size, 0, 0, SIZE, SIZE);
    });
  } finally {
    image.close();
  }
}

/** Makes the picture from one of the images of the app, which are square. */
export async function iconFromUrl(url: string): Promise<Uint8Array> {
  const image = new Image();
  image.src = url;
  await image.decode();
  // Without a crop: an SVG with no size of its own says 150, but the canvas crops it at another size
  return draw((context) => context.drawImage(image, 0, 0, SIZE, SIZE));
}
