import { gameItems } from "./api";
import { LANGUAGES, pickLanguage } from "./languages";

export interface GameItem {
  /** The name of the game, such as `diamond_sword`. */
  id: string;
  name: string;
  /** The positions of its flat picture, or of the top, the front and the right of a block. */
  sides: readonly number[];
}

export interface GameItems {
  items: readonly GameItem[];
  /** PNG files. */
  pictures: readonly Uint8Array<ArrayBuffer>[];
}

/** The answer has the length of a JSON text in four bytes, then the text, and then the files. */
export function readGameItems(answer: ArrayBuffer): GameItems | null {
  if (!answer.byteLength) return null;
  const length = new DataView(answer).getUint32(0, true);
  const text = new TextDecoder().decode(new Uint8Array(answer, 4, length));
  const { items, sizes }: { items: GameItem[]; sizes: number[] } = JSON.parse(text);
  let start = 4 + length;
  const pictures = sizes.map((size) => {
    const picture = new Uint8Array(answer, start, size);
    start += size;
    return picture;
  });
  return { items, pictures };
}

const loaded = new Map<string, Promise<GameItems | null>>();

/** The items of the Minecraft on this computer, or null if there is none. It asks once for each
 * language while the app is open. */
export function loadGameItems(language: string) {
  const code = LANGUAGES[pickLanguage(language)].game;
  const known = loaded.get(code);
  if (known) return known;
  const loading = gameItems(code).then(readGameItems);
  loaded.set(code, loading);
  // The next time can go better
  loading.catch(() => loaded.delete(code));
  return loading;
}

/** What the user sees before they write. */
export const SUGGESTED: readonly string[] = [
  "grass_block",
  "diamond_sword",
  "diamond_pickaxe",
  "golden_apple",
  "crafting_table",
  "furnace",
  "tnt",
  "ender_pearl",
  "ender_eye",
  "nether_star",
  "totem_of_undying",
  "enchanted_book",
  "diamond",
  "emerald",
  "netherite_ingot",
  "redstone",
  "diamond_block",
  "gold_block",
  "bookshelf",
  "obsidian",
  "oak_log",
  "stone",
  "torch",
  "elytra",
  "bow",
  "apple",
  "cake",
  "compass",
  "map",
  "creeper_spawn_egg",
];

const plain = (text: string) =>
  text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

/** Every word must be in the name, or in the name of the game. */
export function findItems(items: readonly GameItem[], text: string): GameItem[] {
  const wanted = plain(text).trim();
  if (!wanted) {
    const byId = new Map(items.map((item) => [item.id, item]));
    return SUGGESTED.flatMap((id) => byId.get(id) ?? []);
  }
  const words = wanted.split(/\s+/);
  const found = items.filter(({ id, name }) => {
    const all = `${plain(name)} ${id.replace(/_/g, " ")}`;
    return words.every((word) => all.includes(word));
  });
  const starts = ({ name }: GameItem) => plain(name).startsWith(wanted);
  return [...found.filter(starts), ...found.filter((item) => !starts(item))];
}
