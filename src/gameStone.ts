import { computed, shallowReactive, watchEffect } from "vue";
import { gameStone, type Accent } from "./api";

/** The address of each picture. The bar of a question shows it at once, because the window already
 * has it. */
const pictures = shallowReactive(new Map<Accent, string>());
const asked = new Set<Accent>();

async function load(accent: Accent) {
  if (asked.has(accent)) return;
  asked.add(accent);
  const bytes = new Uint8Array(await gameStone(accent).catch(() => new ArrayBuffer(0)));
  // Without the game, or with an old one, there is no picture, and nothing else changes
  if (!bytes.length) return;
  pictures.set(accent, `data:image/png;base64,${btoa(String.fromCharCode(...bytes))}`);
}

/** The picture of the stone that gives its color to the app, from the Minecraft on this computer. */
export function useGameStone(accent: () => Accent) {
  watchEffect(() => void load(accent()));
  return computed(() => pictures.get(accent()) ?? null);
}
