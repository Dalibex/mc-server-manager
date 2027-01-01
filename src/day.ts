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
