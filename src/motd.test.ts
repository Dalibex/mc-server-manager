import { expect, test } from "vitest";
import { insertCode, insertSymbol, MOTD_COLORS, MOTD_STYLES, parseMotd, type MotdPart } from "./motd";

const part = (text: string, changes: Partial<MotdPart> = {}): MotdPart => ({
  text,
  color: null,
  bold: false,
  italic: false,
  underlined: false,
  strikethrough: false,
  obfuscated: false,
  ...changes,
});

test("text without codes is one plain part, and an empty text is one empty line", () => {
  expect(parseMotd("A server")).toEqual([[part("A server")]]);
  expect(parseMotd("")).toEqual([[]]);
});

test("each color and each style has its code", () => {
  expect(MOTD_COLORS.map((color) => color.code).join("")).toBe("0123456789abcdef");
  expect(MOTD_STYLES.map((style) => style.code).join("")).toBe("lonmkr");
  for (const { code, hex } of MOTD_COLORS) {
    expect(parseMotd(`§${code}x`)).toEqual([[part("x", { color: hex })]]);
  }
  for (const { code, name } of MOTD_STYLES) {
    if (name === "reset") continue;
    expect(parseMotd(`§${code}x`)).toEqual([[part("x", { [name]: true })]]);
  }
});

test("two styles work at once", () => {
  expect(parseMotd("§lBig §oboth")).toEqual([
    [part("Big ", { bold: true }), part("both", { bold: true, italic: true })],
  ]);
});

test("a color turns the styles off", () => {
  expect(parseMotd("§l§nbold§cred§lboth")).toEqual([
    [
      part("bold", { bold: true, underlined: true }),
      part("red", { color: "#FF5555" }),
      part("both", { color: "#FF5555", bold: true }),
    ],
  ]);
});

test("§r resets the color and the styles", () => {
  expect(parseMotd("§a§kgreen§rplain")).toEqual([
    [part("green", { color: "#55FF55", obfuscated: true }), part("plain")],
  ]);
});

test("colors and styles continue on the second line, and a third line is ignored", () => {
  expect(parseMotd("§6§lGold\nstill\nthird")).toEqual([
    [part("Gold", { color: "#FFAA00", bold: true })],
    [part("still", { color: "#FFAA00", bold: true })],
  ]);
  expect(parseMotd("one\r\ntwo")).toEqual([[part("one")], [part("two")]]);
});

test("codes can be upper case", () => {
  expect(parseMotd("§C§Lx§Ry")).toEqual([
    [part("x", { color: "#FF5555", bold: true }), part("y")],
  ]);
});

test("an unknown code disappears with its letter and changes nothing", () => {
  const text = (motd: string) => parseMotd(motd).map((line) => line.map((p) => p.text).join(""));
  expect(text("a§zb§ c§😀d§§e")).toEqual(["abcde"]);
  expect(parseMotd("§ca§zb").flat().map((p) => p.color)).toEqual(["#FF5555", "#FF5555"]);
});

test("a § at the end of a line shows nothing", () => {
  expect(parseMotd("end§")).toEqual([[part("end")]]);
  expect(parseMotd("§")).toEqual([[]]);
  expect(parseMotd("one§\ntwo")).toEqual([[part("one")], [part("two")]]);
});

test("without a selection, the code goes to the cursor and the cursor after it", () => {
  expect(insertCode("ab", 1, 1, "c")).toEqual({ text: "a§cb", start: 3, end: 3 });
  expect(insertCode("", 0, 0, "l")).toEqual({ text: "§l", start: 2, end: 2 });
});

test("a selection is wrapped and stays selected", () => {
  const result = insertCode("a big server", 2, 5, "l");
  expect(result).toEqual({ text: "a §lbig§r server", start: 4, end: 7 });
  expect(result.text.slice(result.start, result.end)).toBe("big");
});

test("reset goes only before a selection", () => {
  const result = insertCode("§cred", 2, 5, "r");
  expect(result).toEqual({ text: "§c§rred", start: 4, end: 7 });
  expect(result.text.slice(result.start, result.end)).toBe("red");
});

test("puts a symbol in place of the selection", () => {
  expect(insertSymbol("abc", 1, 2, "★")).toEqual({ text: "a★c", start: 2, end: 2 });
});
