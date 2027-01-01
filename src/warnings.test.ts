import { expect, test } from "vitest";
import type { ServerState } from "./api";
import { warningsOf } from "./warnings";

const stopped: ServerState = {
  state: "stopped",
  reason: null,
  port: null,
  control: "none",
  players: null,
  usage: null,
  delays: null,
  visits: [],
  savingIsOff: false,
  error: null,
  work: null,
  result: null,
  willStart: false,
};
const failed = { kind: "backup", error: { code: "diskFull" }, time: 1 } as const;

test("a server where nothing went wrong has no warning", () => {
  expect(warningsOf(undefined, false)).toEqual([]);
  expect(warningsOf(stopped, false)).toEqual([]);
  expect(warningsOf({ ...stopped, reason: { code: "dockerStopped" } }, false)).toEqual([]);
  expect(warningsOf({ ...stopped, result: { ...failed, error: null } }, false)).toEqual([]);
});

test("each thing that went wrong has its own warning", () => {
  expect(warningsOf(undefined, true)).toEqual(["warning.action"]);
  const reason = { code: "closed", detail: "the last lines" } as const;
  expect(warningsOf({ ...stopped, reason, error: "it failed", result: failed }, true)).toEqual([
    "warning.action",
    "warning.docker",
    "tray.closedAlone",
    "tray.backupFailed",
  ]);
  const restore = { ...failed, kind: "restore" } as const;
  expect(warningsOf({ ...stopped, result: restore }, false)).toEqual(["tray.restoreFailed"]);
});

test("a good backup after which the server does not save is not a failed one", () => {
  const result = { ...failed, error: { code: "savingIsOff", detail: "" } } as const;
  expect(warningsOf({ ...stopped, result }, false)).toEqual(["warning.savingIsOff"]);
});
