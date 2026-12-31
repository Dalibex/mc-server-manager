import { gameView, gameViews } from "./api";
import { BANNER } from "./crop";
import { lightImage } from "./picture";

let names: Promise<readonly string[]> | null = null;

/** The landscapes of the Minecraft on this computer, or none without it. It asks once while the app
 * is open. */
export function loadViews(): Promise<readonly string[]> {
  names ??= gameViews().catch(() => {
    // The next time can go better
    names = null;
    return [];
  });
  return names;
}

const images = new Map<string, Promise<string | null>>();

/** The address of a landscape with the shape of a banner, or null if it cannot be read. */
export function viewImage(name: string): Promise<string | null> {
  let image = images.get(name);
  if (!image) {
    image = gameView(name)
      .then((bytes) => (bytes.byteLength ? lightImage(bytes, BANNER) : null))
      .catch(() => null);
    images.set(name, image);
    void image.then((found) => found ?? images.delete(name));
  }
  return image;
}

const numberOf = (text: string) =>
  Array.from(text).reduce((sum, letter) => (sum * 31 + (letter.codePointAt(0) ?? 0)) >>> 0, 7);

/** Gives a landscape to each server, always the same one, and a different one while there are
 * enough. */
export function shareViews(paths: readonly string[], views: readonly string[]) {
  const shared = new Map<string, string>();
  const free = new Set(views);
  // Without an order, the first server of the list would decide for the others
  for (const path of [...paths].sort()) {
    if (!free.size) views.forEach((view) => free.add(view));
    if (!free.size) break;
    let position = numberOf(path) % views.length;
    while (!free.has(views[position])) position = (position + 1) % views.length;
    shared.set(path, views[position]);
    free.delete(views[position]);
  }
  return shared;
}
