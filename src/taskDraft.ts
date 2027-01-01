import type { Task } from "./api";
import { ALL_DAYS } from "./taskTexts";

/** How long before a restart the app can warn the players. */
export const WARNINGS = [0, 5, 10, 15, 30] as const;
/** The core does not accept more letters. */
export const LONGEST = { message: 200, command: 1000 };

/** What the form has. The fields of the other kinds stay while the user looks at each one. */
export interface TaskDraft {
  kind: Task["kind"];
  days: number[];
  /** As a field of the browser writes it, such as "05:00". */
  time: string;
  warnMinutes: number;
  waitsForPlayers: boolean;
  text: string;
  command: string;
}

/** A new restart does not surprise anybody until the user says so. */
export function draftOf(task: Task | null): TaskDraft {
  const two = (number: number) => String(number).padStart(2, "0");
  return {
    kind: task?.kind ?? "restart",
    days: [...(task?.days ?? ALL_DAYS)],
    time: task ? `${two(task.hour)}:${two(task.minute)}` : "05:00",
    warnMinutes: task?.kind === "restart" ? task.warnMinutes : 10,
    waitsForPlayers: task?.kind === "restart" ? task.waitsForPlayers : true,
    text: task?.kind === "message" ? task.text : "",
    command: task?.kind === "command" ? task.command : "",
  };
}

export type DraftProblem = "days" | "time" | "text" | "command";

/** What the user has to correct, in the order of the form. */
export function problemsOf({ kind, days, time, text, command }: TaskDraft): DraftProblem[] {
  const problems: DraftProblem[] = [];
  if (!days.length) problems.push("days");
  if (!/^\d{2}:\d{2}/.test(time)) problems.push("time");
  if (kind === "message" && !text.trim()) problems.push("text");
  // The core reads it in the same way
  if (kind === "command" && !/^[^-]/.test(command.trim().replace(/^\/+/, ""))) {
    problems.push("command");
  }
  return problems;
}

function actionOf(draft: TaskDraft) {
  const { kind, warnMinutes, waitsForPlayers } = draft;
  switch (kind) {
    case "restart":
      return { kind, warnMinutes, waitsForPlayers };
    case "message":
      return { kind, text: draft.text.trim() };
    case "command":
      return { kind, command: draft.command.trim() };
    default:
      return kind satisfies never;
  }
}

/** The task that the core saves. `before` is the one that the user changes. */
export function taskOf(draft: TaskDraft, before: Task | null): Task {
  const [hour, minute] = draft.time.split(":").map(Number);
  return {
    id: before?.id ?? "",
    isOn: before?.isOn ?? true,
    days: ALL_DAYS.filter((day) => draft.days.includes(day)),
    hour,
    minute,
    ...actionOf(draft),
  };
}
