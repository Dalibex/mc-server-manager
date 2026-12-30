/** A piece of the MOTD with one look. */
export interface MotdPart {
  text: string;
  /** As `#RRGGBB`, or null for the color that the list of the game uses. */
  color: string | null;
  bold: boolean;
  italic: boolean;
  underlined: boolean;
  strikethrough: boolean;
  obfuscated: boolean;
}

export const MOTD_COLORS = [
  { code: "0", name: "black", hex: "#000000" },
  { code: "1", name: "dark_blue", hex: "#0000AA" },
  { code: "2", name: "dark_green", hex: "#00AA00" },
  { code: "3", name: "dark_aqua", hex: "#00AAAA" },
  { code: "4", name: "dark_red", hex: "#AA0000" },
  { code: "5", name: "dark_purple", hex: "#AA00AA" },
  { code: "6", name: "gold", hex: "#FFAA00" },
  { code: "7", name: "gray", hex: "#AAAAAA" },
  { code: "8", name: "dark_gray", hex: "#555555" },
  { code: "9", name: "blue", hex: "#5555FF" },
  { code: "a", name: "green", hex: "#55FF55" },
  { code: "b", name: "aqua", hex: "#55FFFF" },
  { code: "c", name: "red", hex: "#FF5555" },
  { code: "d", name: "light_purple", hex: "#FF55FF" },
  { code: "e", name: "yellow", hex: "#FFFF55" },
  { code: "f", name: "white", hex: "#FFFFFF" },
] as const;

export const MOTD_STYLES = [
  { code: "l", name: "bold" },
  { code: "o", name: "italic" },
  { code: "n", name: "underlined" },
  { code: "m", name: "strikethrough" },
  { code: "k", name: "obfuscated" },
  { code: "r", name: "reset" },
] as const;

type Look = Omit<MotdPart, "text">;

const PLAIN: Look = {
  color: null,
  bold: false,
  italic: false,
  underlined: false,
  strikethrough: false,
  obfuscated: false,
};

function withCode(look: Look, code: string): Look {
  const color = MOTD_COLORS.find((color) => color.code === code);
  // As in Java Edition, a color also turns the styles off
  if (color) return { ...PLAIN, color: color.hex };
  const style = MOTD_STYLES.find((style) => style.code === code)?.name;
  if (style === "reset") return PLAIN;
  return style ? { ...look, [style]: true } : look;
}

/** The lines that the game shows, which are two at most. */
export function parseMotd(text: string): MotdPart[][] {
  let look = PLAIN;
  return text
    .split(/\r?\n/)
    .slice(0, 2)
    .map((line) => {
      const parts: MotdPart[] = [];
      // With the group, the pieces alternate: text, code, text, code...
      line.split(/§(.?)/u).forEach((piece, index) => {
        if (index % 2) look = withCode(look, piece.toLowerCase());
        else if (piece) parts.push({ text: piece, ...look });
      });
      return parts;
    });
}

/** Letters of the font of the game that look good in a message. */
export const MOTD_SYMBOLS = ["★", "✦", "❤", "⚔", "☠", "⛏", "⚡", "☀", "❄", "»", "«", "•", "✔"];

/** Puts a symbol at the cursor, in place of the selection. */
export function insertSymbol(text: string, start: number, end: number, symbol: string) {
  const position = start + symbol.length;
  return { text: text.slice(0, start) + symbol + text.slice(end), start: position, end: position };
}

/**
 * Puts a code at the cursor, or around the selection. Returns the new selection, which has the same
 * letters.
 */
export function insertCode(text: string, start: number, end: number, code: string) {
  const prefix = `§${code}`;
  const suffix = start === end || code === "r" ? "" : "§r";
  return {
    text: text.slice(0, start) + prefix + text.slice(start, end) + suffix + text.slice(end),
    start: start + prefix.length,
    end: end + prefix.length,
  };
}
