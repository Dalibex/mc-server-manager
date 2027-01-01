/** Without a unit, a number up to this one means gigabytes, because no server works with so few
 * megabytes. */
const MOST_GIGABYTES = 128;

/** Reads an amount such as `2048`, `2048 MB`, `8G` or `6,5 GB`, in megabytes. */
export function parseMemory(text: string): number | null {
  const parts = /^\s*(\d+(?:[.,]\d+)?)\s*([mg])?(?:i?b)?\s*$/i.exec(text);
  if (!parts) return null;
  const amount = Number(parts[1].replace(",", "."));
  const unit = parts[2]?.toLowerCase() ?? (amount <= MOST_GIGABYTES ? "g" : "m");
  return Math.round(unit === "g" ? amount * 1024 : amount);
}

/** Writes an amount as the user would type it, without rounding. */
export const memoryText = (mb: number) => (mb % 1024 ? `${mb} MB` : `${mb / 1024} GB`);

/** Java does not open the game with less. */
export const LEAST_MEMORY = 512;
const MOST_MEMORY = 1024 * 1024;

/** Writes an amount as the image for Docker takes it, such as `4G` or `1536M`. It gives nothing for a
 * text that the core would refuse. */
export function dockerMemory(text: string): string | null {
  const mb = parseMemory(text);
  if (mb === null || mb < LEAST_MEMORY || mb > MOST_MEMORY) return null;
  return mb % 1024 ? `${mb}M` : `${mb / 1024}G`;
}
