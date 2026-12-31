export type Day = "today" | "yesterday" | "earlier";

/** How far a moment is in the calendar of the user. Both are in milliseconds. */
export function dayOf(time: number, now: number): Day {
  const date = new Date(now);
  // A day does not always have 24 hours
  const start = (daysAgo: number) =>
    new Date(date.getFullYear(), date.getMonth(), date.getDate() - daysAgo).getTime();
  if (time >= start(0)) return "today";
  return time >= start(1) ? "yesterday" : "earlier";
}
