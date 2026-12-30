import { playerSkin } from "./api";
import { changePreferences } from "./preferences";

/** Mojang limits the requests, and a server can remember hundreds of players. */
const AT_ONCE = 3;

const skins = new Map<string, Promise<string | null>>();
const waiting: (() => void)[] = [];
let running = 0;

async function inTurn<T>(task: () => Promise<T>): Promise<T> {
  if (running >= AT_ONCE) await new Promise<void>((resolve) => waiting.push(resolve));
  running++;
  try {
    return await task();
  } finally {
    running--;
    waiting.shift()?.();
  }
}

/** The bytes of a PNG file, as the address of an image. */
export function imageOf(bytes: ArrayBuffer): string | null {
  if (!bytes.byteLength) return null;
  const letters = Array.from(new Uint8Array(bytes), (byte) => String.fromCharCode(byte));
  return `data:image/png;base64,${btoa(letters.join(""))}`;
}

/** The skin of a player, or null for the generic face. It asks once while the app is open. */
export function skinOf(name: string, uuid: string | null): Promise<string | null> {
  const key = `${uuid} ${name}`;
  let skin = skins.get(key);
  if (!skin) {
    skin = inTurn(() => playerSkin(name, uuid)).then(imageOf, () => {
      // Without a connection, the next look can have more luck
      skins.delete(key);
      return null;
    });
    skins.set(key, skin);
  }
  return skin;
}

export const forgetSkins = () => skins.clear();

export async function changeSkins(show: boolean) {
  await changePreferences({ showSkins: show });
  // The core gave no skin while they were off
  forgetSkins();
}
