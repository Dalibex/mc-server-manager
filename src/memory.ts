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
