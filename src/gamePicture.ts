import type { GameItem, GameItems } from "./gameItems";

/** The game paints these gray pictures with a color that changes with the place or the item. */
const GRASS = "#91bd59";
const LEAVES = "#77ab2f";
const TINTS: Record<string, string> = {
  short_grass: GRASS,
  tall_grass: GRASS,
  fern: GRASS,
  large_fern: GRASS,
  bush: GRASS,
  vine: LEAVES,
  oak_leaves: LEAVES,
  jungle_leaves: LEAVES,
  acacia_leaves: LEAVES,
  dark_oak_leaves: LEAVES,
  mangrove_leaves: LEAVES,
  birch_leaves: "#80a755",
  spruce_leaves: "#619961",
  lily_pad: "#208030",
  leather_helmet: "#a06540",
  leather_chestplate: "#a06540",
  leather_leggings: "#a06540",
  leather_boots: "#a06540",
  leather_horse_armor: "#a06540",
};

function canvasOf(size: number) {
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("the image could not be drawn");
  context.imageSmoothingEnabled = false;
  return { canvas, context };
}

/** One side with its color and its shadow. A picture that moves has its moments one below another,
 * and this takes the first one. */
function sideOf(picture: ImageBitmap, tint: string | null, shadow: number) {
  const { width } = picture;
  const { canvas, context } = canvasOf(width);
  context.drawImage(picture, 0, 0);
  if (tint) {
    context.globalCompositeOperation = "multiply";
    context.fillStyle = tint;
    context.fillRect(0, 0, width, width);
    // The color must not fill the holes
    context.globalCompositeOperation = "destination-in";
    context.drawImage(picture, 0, 0);
  }
  context.globalCompositeOperation = "source-atop";
  context.fillStyle = `rgb(0 0 0 / ${shadow})`;
  context.fillRect(0, 0, width, width);
  return canvas;
}

/** Larger than the icon, so that the diagonals of a block are smooth when it gets smaller. */
const LARGE = 256;
/** The box of a block in the inventory: half of its width, and the height of its sides. */
const HALF = 112;
const TALL = 124;

/** Where each side goes: its corner, and where its two edges end. */
const PLACES = [
  { x: LARGE / 2, y: 0, across: [HALF, HALF / 2], down: [-HALF, HALF / 2] },
  { x: LARGE / 2 - HALF, y: HALF / 2, across: [HALF, HALF / 2], down: [0, TALL] },
  { x: LARGE / 2, y: HALF, across: [HALF, -HALF / 2], down: [0, TALL] },
] as const;
const SHADOWS = [0, 0.2, 0.4];
const TOP = (LARGE - HALF - TALL) / 2;

/** Returns a function that paints an item of the game in a square, as its inventory shows it. */
export async function pictureOf({ id, sides }: GameItem, { pictures }: GameItems) {
  const opened = await Promise.all(
    sides.map((side) => createImageBitmap(new Blob([pictures[side]], { type: "image/png" }))),
  );
  const { canvas, context } = canvasOf(LARGE);
  const tint = TINTS[id] ?? null;
  if (opened.length === 1) {
    context.drawImage(sideOf(opened[0], tint, 0), 0, 0, LARGE, LARGE);
  } else {
    PLACES.forEach(({ x, y, across, down }, index) => {
      // Only the top of the grass changes its color
      const color = id === "grass_block" ? (index === 0 ? GRASS : null) : tint;
      const side = sideOf(opened[index], color, SHADOWS[index]);
      const unit = 1 / side.width;
      context.setTransform(
        across[0] * unit,
        across[1] * unit,
        down[0] * unit,
        down[1] * unit,
        x,
        y + TOP,
      );
      context.drawImage(side, 0, 0);
    });
  }
  for (const picture of opened) picture.close();
  const isFlat = opened.length === 1;
  return (target: CanvasRenderingContext2D) => {
    const { width, height } = target.canvas;
    target.clearRect(0, 0, width, height);
    // A flat one keeps its pixels
    target.imageSmoothingEnabled = !isFlat;
    target.imageSmoothingQuality = "high";
    target.drawImage(canvas, 0, 0, width, height);
  };
}
