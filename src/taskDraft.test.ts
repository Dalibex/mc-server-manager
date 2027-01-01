import { expect, test, vi } from "vitest";
import type { Task } from "./api";
import { draftOf, problemsOf, taskOf } from "./taskDraft";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

test("a new task is a restart every day that nobody has to fear", () => {
  expect(taskOf(draftOf(null), null)).toEqual({
    id: "",
    isOn: true,
    days: [1, 2, 3, 4, 5, 6, 7],
    hour: 5,
    minute: 0,
    kind: "restart",
    warnMinutes: 10,
    waitsForPlayers: true,
  });
});

test("a change keeps the task and leaves only the fields of its kind", () => {
  const before: Task = {
    id: "a",
    isOn: false,
    days: [6],
    hour: 20,
    minute: 7,
    kind: "message",
    text: "Hola",
  };
  expect(taskOf(draftOf(before), before)).toEqual(before);
  const draft = { ...draftOf(before), kind: "command" as const, command: " /say hi ", days: [7, 1] };
  expect(taskOf(draft, before)).toEqual({
    id: "a",
    isOn: false,
    days: [1, 7],
    hour: 20,
    minute: 7,
    kind: "command",
    command: "/say hi",
  });
});

test("says what is missing in each kind", () => {
  const draft = { ...draftOf(null), days: [], time: "" };
  expect(problemsOf(draft)).toEqual(["days", "time"]);
  expect(problemsOf({ ...draftOf(null), kind: "message", text: "  " })).toEqual(["text"]);
  for (const command of ["", " / ", "--help", "/-a"]) {
    expect(problemsOf({ ...draftOf(null), kind: "command", command })).toEqual(["command"]);
  }
  expect(problemsOf({ ...draftOf(null), kind: "command", command: "/time set day" })).toEqual([]);
});
