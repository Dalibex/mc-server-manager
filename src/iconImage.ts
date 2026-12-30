/** The game only shows a picture of this size. */
const SIZE = 64;

/** The largest square in the middle of an image. */
export function cropOf(width: number, height: number) {
  const size = Math.min(width, height);
  return { x: (width - size) / 2, y: (height - size) / 2, size };
}

async function draw(image: CanvasImageSource, width: number, height: number): Promise<Uint8Array> {
  const canvas = document.createElement("canvas");
  canvas.width = SIZE;
  canvas.height = SIZE;
  const context = canvas.getContext("2d");
  if (!context || !width || !height) throw new Error("the image is empty");
  const { x, y, size } = cropOf(width, height);
  // Pixel art keeps its edges when it grows
  context.imageSmoothingEnabled = size > SIZE;
  context.imageSmoothingQuality = "high";
  context.drawImage(image, x, y, size, size, 0, 0, SIZE, SIZE);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("the image could not be written");
  return new Uint8Array(await blob.arrayBuffer());
}

/** Makes the picture from a file of the user. It fails if the file is not an image. */
export async function iconFromFile(file: Blob): Promise<Uint8Array> {
  const image = await createImageBitmap(file);
  try {
    return await draw(image, image.width, image.height);
  } finally {
    image.close();
  }
}

/** Makes the picture from one of the images of the app, which are square. */
export async function iconFromUrl(url: string): Promise<Uint8Array> {
  const image = new Image();
  image.src = url;
  await image.decode();
  // An SVG without a size of its own can say zero
  return draw(image, image.naturalWidth || SIZE, image.naturalHeight || SIZE);
}
