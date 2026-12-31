import { expect, test } from "vitest";
import { findItems, readGameItems, SUGGESTED } from "./gameItems";

/** The same shape that `game_items` writes in `src-tauri/src/lib.rs`. */
function answer(index: object, ...files: number[][]): ArrayBuffer {
  const text = new TextEncoder().encode(JSON.stringify(index));
  const bytes = new Uint8Array(4 + text.length + files.flat().length);
  new DataView(bytes.buffer).setUint32(0, text.length, true);
  bytes.set(text, 4);
  bytes.set(files.flat(), 4 + text.length);
  return bytes.buffer;
}

test("separates the items and their pictures", () => {
  const items = [
    { id: "apple", name: "Manzana", sides: [0] },
    { id: "tnt", name: "Dinamita", sides: [1, 0, 0] },
  ];
  const read = readGameItems(answer({ items, sizes: [2, 3] }, [1, 2], [3, 4, 5]));
  expect(read?.items).toEqual(items);
  expect(read?.pictures.map((picture) => Array.from(picture))).toEqual([
    [1, 2],
    [3, 4, 5],
  ]);
});

test("without the game there are no items", () => {
  expect(readGameItems(new ArrayBuffer(0))).toBeNull();
});

const named = (id: string, name: string) => ({ id, name, sides: [0] });

test("finds an item by its name without accents, or by its name in the game", () => {
  const items = [
    named("raw_iron_block", "Bloque de hierro en bruto"),
    named("iron_ingot", "Lingote de hierro"),
    named("cobblestone", "Roca"),
    named("lapis_lazuli", "Lapislázuli"),
  ];
  const ids = (text: string) => findItems(items, text).map(({ id }) => id);
  expect(ids("hierro")).toEqual(["raw_iron_block", "iron_ingot"]);
  expect(ids("HIERRO lingote")).toEqual(["iron_ingot"]);
  expect(ids("lapislazuli")).toEqual(["lapis_lazuli"]);
  expect(ids("cobble")).toEqual(["cobblestone"]);
  expect(ids("nothing")).toEqual([]);
});

test("the ones that start with the text come first", () => {
  const items = [named("a", "Hacha de oro"), named("b", "Oro en bruto")];
  expect(findItems(items, "oro").map(({ id }) => id)).toEqual(["b", "a"]);
});

test("without a text it suggests the best known ones that this version has", () => {
  const items = [named("stick", "Palo"), named("tnt", "Dinamita"), named("grass_block", "Césped")];
  expect(SUGGESTED.indexOf("grass_block")).toBeLessThan(SUGGESTED.indexOf("tnt"));
  expect(findItems(items, "  ").map(({ id }) => id)).toEqual(["grass_block", "tnt"]);
});
