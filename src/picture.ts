import { cropOf, ICON, type Crop, type Size } from "./crop";

type Paint = (context: CanvasRenderingContext2D) => void;

function draw({ width, height }: Size, paint: Paint) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("the image could not be drawn");
  context.imageSmoothingQuality = "high";
  paint(context);
  return canvas;
}

const paintCrop =
  (image: ImageBitmap, picture: Size, { x, y, width, height }: Crop): Paint =>
  (context) => {
    // Pixel art keeps its edges when it grows
    context.imageSmoothingEnabled = width > picture.width;
    context.drawImage(image, x, y, width, height, 0, 0, picture.width, picture.height);
  };

/** Paints a picture of an exact size, and returns its PNG file. */
export async function drawPicture(size: Size, paint: Paint): Promise<Uint8Array<ArrayBuffer>> {
  const canvas = draw(size, paint);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("the image could not be written");
  return new Uint8Array(await blob.arrayBuffer());
}

/** Makes a picture from a part of an image. */
export const pictureFromCrop = (image: ImageBitmap, picture: Size, crop: Crop) =>
  drawPicture(picture, paintCrop(image, picture, crop));

/** Makes a picture of one color. Without a color it is transparent, so that it follows the theme. */
export const pictureOfColor = (picture: Size, color: string | null) =>
  drawPicture(picture, (context) => {
    if (color === null) return;
    context.fillStyle = color;
    context.fillRect(0, 0, picture.width, picture.height);
  });

/** Makes an icon from one of the images of the app, which are square. */
export async function iconFromUrl(url: string): Promise<Uint8Array> {
  const image = new Image();
  image.src = url;
  await image.decode();
  // Without a crop: an SVG with no size of its own says 150, but the canvas crops it at another size
  return drawPicture(ICON, (context) =>
    context.drawImage(image, 0, 0, ICON.width, ICON.height),
  );
}

/** The middle of an image, as the address of a light one. The page can show many of them. */
export async function lightImage(bytes: ArrayBuffer | Uint8Array<ArrayBuffer>, picture: Size) {
  const image = await createImageBitmap(new Blob([bytes]));
  try {
    const canvas = draw(picture, paintCrop(image, picture, cropOf(image, picture)));
    // It keeps what is transparent. A system without this format writes a PNG file, which does too.
    return canvas.toDataURL("image/webp", 0.88);
  } finally {
    image.close();
  }
}
