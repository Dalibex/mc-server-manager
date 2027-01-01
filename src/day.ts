/** Writes how long ago a moment was, such as `48 minutes ago`. Both are in milliseconds. */
export function agoText(time: number, now: number, locale: string): string {
  const minutes = Math.max(1, Math.floor((now - time) / 60_000));
  const hours = Math.floor(minutes / 60);
  const format = new Intl.RelativeTimeFormat(locale);
  if (!hours) return format.format(-minutes, "minute");
  return hours < 24 ? format.format(-hours, "hour") : format.format(-Math.floor(hours / 24), "day");
}

export type Day = "today" | "yesterday" | "earlier";

/** The midnight of a day before `now`. A day does not always have 24 hours. */
function startOf(now: number, daysAgo: number) {
  const date = new Date(now);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() - daysAgo).getTime();
}

/** How far a moment is in the calendar of the user. Both are in milliseconds. */
export function dayOf(time: number, now: number): Day {
  if (time >= startOf(now, 0)) return "today";
  return time >= startOf(now, 1) ? "yesterday" : "earlier";
}

/** Whether the name of its day is enough to know when a moment was. A week ago, it was the one of
 * today. */
export const isThisWeek = (time: number, now: number) => time >= startOf(now, 6);
