import { useI18n } from "vue-i18n";
import type { Task, TaskState } from "./api";
import { dayOf } from "./day";
import { useErrorText } from "./errors";

export const ALL_DAYS = [1, 2, 3, 4, 5, 6, 7] as const;
type Weekday = (typeof ALL_DAYS)[number];

/** Explains the tasks in words, such as "Every day at 5:00". */
export function useTaskTexts() {
  const { t, d } = useI18n();
  const errorText = useErrorText();

  /** Some languages count the hours, and only one of them is singular. */
  const withHour = (key: "tasks.at" | "tasks.until", date: Date) =>
    t(key, { time: d(date, "hour") }, date.getHours() === 1 ? 1 : 2);

  function whenText({ days, hour, minute }: Task) {
    const at = withHour("tasks.at", new Date(2024, 0, 1, hour, minute));
    const chosen = ALL_DAYS.filter((day) => days.includes(day));
    if (chosen.length === 7) return t("tasks.everyDay", { at });
    if (chosen.join() === "1,2,3,4,5") return t("tasks.weekdays", { at });
    const names = chosen.map((day: Weekday) => t(`tasks.days.${day}`));
    const last = names.pop() ?? "";
    const others = names.join(", ");
    return t("tasks.onDays", { days: others ? t("tasks.and", { others, last }) : last, at });
  }

  function whatText(task: Task) {
    switch (task.kind) {
      case "message":
        return t("tasks.writes", { text: task.text });
      case "command":
        return t("tasks.sends", { command: task.command });
      case "restart": {
        const { warnMinutes: minutes, waitsForPlayers } = task;
        if (minutes) return t(`tasks.restart.${waitsForPlayers ? "both" : "warns"}`, { minutes });
        return t(`tasks.restart.${waitsForPlayers ? "waits" : "none"}`);
      }
      default:
        return task satisfies never;
    }
  }

  /** What the task does now, or how it went the last time. */
  function resultText({ last, now }: TaskState, today: number) {
    if (now?.state === "running") return t("tasks.running");
    if (now) {
      return t("tasks.waiting", { until: withHour("tasks.until", new Date(now.until * 1000)) });
    }
    if (!last) return null;
    const date = new Date(last.time * 1000);
    const day = dayOf(date.getTime(), today);
    const when = { at: withHour("tasks.at", date), date: d(date, "day") };
    const { outcome } = last;
    if (outcome.code === "done") return t(`tasks.last.${day}`, when);
    const reason =
      outcome.code === "failed" ? errorText(outcome.detail) : t(`tasks.reason.${outcome.code}`);
    return t(`tasks.notDone.${day}`, { ...when, reason });
  }

  /** An hour inside a sentence, such as "at 5:00". */
  const atText = (date: Date) => withHour("tasks.at", date);

  return { whenText, whatText, resultText, atText };
}
