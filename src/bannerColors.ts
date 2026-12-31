/** The plain colors that a banner can have. The names are the ones of their texts. */
export const BANNER_COLORS = {
  emerald: "#1f9d61",
  lime: "#7fb238",
  turquoise: "#1a9c9c",
  sky: "#3b8fd9",
  night: "#2b3f87",
  purple: "#7a4fc4",
  pink: "#d4679f",
  red: "#b9383c",
  orange: "#dd7527",
  gold: "#dca63a",
  earth: "#7a5238",
  obsidian: "#2a2140",
  snow: "#dfe7ee",
} as const;

export type BannerColor = keyof typeof BANNER_COLORS;
