import { expect, test } from "vitest";
import type { Backup, Server, ServerState } from "./api";
import { healthOf, type Health } from "./health";

const DAY = 86_400;
/** In seconds, like the times of the core. */
const NOW = 100 * DAY;

const running: ServerState = {
  state: "running",
  port: 25565,
  control: "console",
  players: null,
  usage: null,
  delays: { recent: 0, longestMs: 0, sinceStart: 0 },
  visits: [],
  savingIsOff: false,
  error: null,
  work: null,
  result: null,
  willStart: false,
  recovered: null,
};
const stopped: ServerState = { ...running, state: "stopped", reason: null, delays: null };
const backup = (fileName: string, daysAgo: number) =>
  ({ fileName, modified: NOW - daysAgo * DAY }) as Backup;
const own = backup("mcsm-auto-1.zip", 1);
const failed = { kind: "backup", error: { code: "diskFull" }, time: NOW - 60 } as const;
const delays = (recent: number, sinceStart = recent, longestMs = 2500) => ({
  delays: { recent, longestMs: recent ? longestMs : 0, sinceStart },
});

const look = (state: ServerState, more: Partial<Parameters<typeof healthOf>[0]> = {}) =>
  healthOf({
    server: { data: "/servers/one", problem: null } as Server,
    state,
    backups: [own],
    now: NOW * 1000,
    closed: null,
    hasFailed: false,
    hasWorld: true,
    cannotBackUp: false,
    hasAutomaticBackups: false,
    ...more,
  });
const names = (health: Health | null) =>
  health && [health.mood, ...[health.title, ...health.others, ...health.facts].map(({ name }) => name)];

test("a server that is on time and has a checked backup is doing well", () => {
  expect(look(running)).toEqual({
    mood: "good",
    title: { name: "health.good" },
    others: [],
    facts: [{ name: "health.noDelays" }, { name: "health.backup", time: own.modified * 1000 }],
  });
  const manual = backup("mcsm-manual-1.zip", 1);
  expect(look(running, { backups: [manual] })?.mood).toBe("good");
});

test("one short delay is not a slow server, and two are", () => {
  const one = look({ ...running, ...delays(1, 4) });
  expect(one?.mood).toBe("good");
  expect(one?.facts[0]).toEqual({ name: "health.delays", count: 1 });
  const two = look({ ...running, ...delays(2, 4) });
  expect([two?.mood, two?.title]).toEqual(["bad", { name: "health.slow" }]);
  expect(two?.facts[0]).toEqual({ name: "health.delays", count: 2 });
  // The old ones do not make it slow, but the app does not say that there were none
  const old = look({ ...running, ...delays(0, 4) });
  expect(old?.mood).toBe("good");
  expect(old?.facts[0]).toEqual({ name: "health.oldDelays", count: 4 });
});

test("one delay of ten seconds is a slow server", () => {
  expect(look({ ...running, ...delays(1, 1, 9999) })?.mood).toBe("good");
  const long = look({ ...running, ...delays(1, 1, 10_400) });
  expect(names(long)).toEqual(["bad", "health.slow", "health.longDelay", "health.backup"]);
  expect(long?.facts[0]).toEqual({ name: "health.longDelay", count: 10 });
});

test("the most important thing is the title, and the others go under it", () => {
  const slow = { ...running, ...delays(5) };
  expect(names(look({ ...slow, result: failed }, { backups: [] }))).toEqual([
    "bad",
    "health.slow",
    "tray.backupFailed",
    "health.noBackup",
    "health.delays",
  ]);
  const everything = { ...slow, savingIsOff: true, error: "no" };
  expect(names(look(everything, { hasFailed: true, cannotBackUp: true }))).toEqual([
    "bad",
    "warning.savingIsOff",
    "health.slow",
    "health.cannotBackUp",
    "warning.docker",
    "warning.action",
    "health.turnSavingOn",
    "health.delays",
    "health.backup",
  ]);
  expect(names(look({ ...running, result: failed }))).toEqual([
    "bad",
    "tray.backupFailed",
    "health.noDelays",
    "health.backup",
  ]);
});

const recovered = { closed: NOW - 3600, times: 1, lines: "the last lines" };

test("a server that the app has started again is not doing well", () => {
  expect(names(look({ ...running, recovered }))).toEqual([
    "bad",
    "warning.recovered",
    "health.noDelays",
    "health.backup",
  ]);
  // It matters more than what happens now, except a world that nobody saves
  const slow = { ...running, ...delays(5), recovered };
  expect(names(look(slow, { backups: [] }))?.slice(0, 4)).toEqual([
    "bad",
    "warning.recovered",
    "health.slow",
    "health.noBackup",
  ]);
  const off = look({ ...slow, savingIsOff: true });
  expect(off?.title.name).toBe("warning.savingIsOff");
  expect(off?.others.map(({ name }) => name)).toEqual(["warning.recovered", "health.slow"]);
});

test("also says that it closed by itself while it starts or does not answer", () => {
  const starting: ServerState = { ...running, state: "starting", recovered };
  expect(names(look(starting, { backups: [] }))).toEqual(["bad", "warning.recovered"]);
  expect(names(look(starting, { cannotBackUp: true }))).toEqual([
    "bad",
    "warning.recovered",
    "health.cannotBackUp",
  ]);
});

test("never says that it goes well next to something that went wrong", () => {
  const restore = { ...failed, kind: "restore" } as const;
  const title = (health: Health | null) => health?.title.name;
  expect(title(look({ ...running, result: restore }))).toBe("tray.restoreFailed");
  expect(title(look({ ...running, error: "no" }))).toBe("warning.docker");
  expect(title(look(running, { hasFailed: true }))).toBe("warning.action");
  expect(title(look(running, { cannotBackUp: true }))).toBe("health.cannotBackUp");
});

test("a server that does not save is not well, also after the user has read it", () => {
  const read = look({ ...running, savingIsOff: true, result: null });
  expect([read?.mood, read?.title.name]).toEqual(["bad", "warning.savingIsOff"]);
  // The notice is still there, and the text is not twice
  const savingIsOff = { ...failed, error: { code: "savingIsOff", detail: "" } } as const;
  const unread = look({ ...running, savingIsOff: true, result: savingIsOff });
  expect([unread?.title.name, unread?.others]).toEqual(["warning.savingIsOff", []]);
});

test("the copy of the world before a restore is not a checked backup", () => {
  // The user has restored one from another place, and the world before it could be damaged
  const before = backup("mcsm-before-restore-1.zip", 0);
  expect(names(look(running, { backups: [before] }))).toEqual([
    "partly",
    "health.isOn",
    "health.noDelays",
    "health.otherBackup",
  ]);
  expect(look(running, { backups: [before, own] })?.facts[1]).toEqual({
    name: "health.backup",
    time: own.modified * 1000,
  });
});

test("after a backup that fails, the copy before a restore is not the good one", () => {
  const before = backup("mcsm-before-restore-1.zip", 0);
  // It is also newer than the failure, and says nothing about it
  const state = { ...running, result: { ...failed, time: NOW - DAY / 2 } };
  expect(names(look(state, { backups: [before] }))).toEqual([
    "bad",
    "tray.backupFailed",
    "health.noDelays",
    "health.otherBackup",
  ]);
  const both = look(state, { backups: [before, own] });
  expect(both?.title.name).toBe("tray.backupFailed");
  expect(both?.facts[1]).toEqual({ name: "health.backup", time: own.modified * 1000 });
});

test("a backup that failed is not the last one if a later one is good", () => {
  const state = { ...running, result: { ...failed, time: own.modified - 60 } };
  expect(look(state)?.mood).toBe("good");
  // Nobody has checked the one of another program
  expect(look(state, { backups: [backup("world.zip", 0)] })?.title.name).toBe("tray.backupFailed");
});

test("does not say that it goes well when it cannot know", () => {
  // The console of a server from outside the app, or the first minute
  expect(names(look({ ...running, delays: null }))).toEqual([
    "partly",
    "health.isOn",
    "health.backup",
  ]);
  // An error with the folder of the backups
  expect(names(look(running, { backups: null }))).toEqual([
    "partly",
    "health.isOn",
    "health.noDelays",
  ]);
  // The world is in a volume of Docker, so nobody knows whether the user copies it
  const volume = { server: { data: null, problem: null } as Server, backups: [] };
  expect(names(look({ ...running, delays: null }, volume))).toEqual(["partly", "health.isOn"]);
  // The app could not read all of the server
  const problem = { server: { data: "/one", problem: "a file is damaged" } as Server };
  expect(look(running, problem)?.mood).toBe("partly");
});

test("only a backup that the app has checked proves that there is one", () => {
  const other = backup("world.zip", 0.5);
  expect(names(look(running, { backups: [other] }))).toEqual([
    "partly",
    "health.isOn",
    "health.noDelays",
    "health.otherBackup",
  ]);
  // The checked one matters more, and the user also knows about the newer one
  const both = look(running, { backups: [other, own] });
  expect(both?.mood).toBe("good");
  expect(both?.facts.slice(1)).toEqual([
    { name: "health.backup", time: own.modified * 1000 },
    { name: "health.newerBackup", time: other.modified * 1000 },
  ]);
  const older = look(running, { backups: [own, backup("world.zip", 3)] });
  expect(older?.facts).toHaveLength(2);
});

test("an old backup needs attention if the server ran long after it", () => {
  const old = backup("mcsm-manual-1.zip", 12);
  expect(look(running, { backups: [backup("mcsm-manual-1.zip", 7)] })?.mood).toBe("good");
  const health = look(running, { backups: [old] });
  expect(health?.mood).toBe("bad");
  expect(health?.title).toEqual({ name: "health.oldBackup", time: old.modified * 1000 });
  expect(names(health)?.slice(2), "its date is only in the title").toEqual(["health.noDelays"]);

  const closed = (daysAgo: number) => ({ backups: [old], closed: (NOW - daysAgo * DAY) * 1000 });
  expect(names(look(stopped, closed(2)))).toEqual(["bad", "health.oldBackup"]);
  expect(look(stopped, closed(6)), "it ran for six days more").toBeNull();
  expect(look(stopped, { backups: [old] }), "nobody knows when it closed").toBeNull();
});

test("a server that closed a minute after its backup has a good one for ever", () => {
  for (const daysAgo of [8, 300]) {
    const last = { ...own, modified: NOW - daysAgo * DAY };
    const closed = (last.modified + 60) * 1000;
    expect(look(stopped, { backups: [last], closed }), `${daysAgo} days`).toBeNull();
  }
});

test("with automatic backups, the age of the last one is only a fact", () => {
  // They count minutes with players, so nobody has played for that long
  const last = backup("mcsm-auto-1.zip", 12);
  expect(look(running, { backups: [last], hasAutomaticBackups: true })).toEqual({
    mood: "good",
    title: { name: "health.good" },
    others: [],
    facts: [{ name: "health.noDelays" }, { name: "health.backup", time: last.modified * 1000 }],
  });
});

test("without a console, the way to save again is another start", () => {
  const off = { ...running, savingIsOff: true };
  expect(look(off)?.facts[0].name).toBe("health.turnSavingOn");
  expect(look({ ...off, control: "none" })?.facts[0].name).toBe("health.restartToSave");
});

test("a stopped server only says what needs attention about its backups", () => {
  expect(look(stopped)).toBeNull();
  expect(look({ ...stopped, error: "no" }, { hasFailed: true })).toBeNull();
  expect(names(look(stopped, { backups: [] }))).toEqual(["bad", "health.noBackup"]);
  expect(names(look({ ...stopped, result: failed }))).toEqual([
    "bad",
    "tray.backupFailed",
    "health.backup",
  ]);
  // A server that has never opened has nothing to copy
  expect(look(stopped, { backups: [], hasWorld: false })).toBeNull();
  expect(look(stopped, { backups: null })).toBeNull();
});

test("says nothing next to why a server closed, or while it changes", () => {
  const reason = { code: "closed", detail: "the last lines" } as const;
  expect(look({ ...stopped, reason }, { backups: [] })).toBeNull();
  expect(look({ ...running, state: "starting" }, { backups: [] })).toBeNull();
  const stopping: ServerState = { ...stopped, state: "stopping" };
  expect(look(stopping, { backups: [] })).toBeNull();
  const silent = { state: "unknown", reason: { code: "notResponding" } } as const;
  expect(look({ ...running, ...silent }, { backups: [] })).toBeNull();
  // Except the answer to what the user has just asked for
  expect(names(look(stopping, { backups: [], cannotBackUp: true }))).toEqual([
    "bad",
    "health.cannotBackUp",
  ]);
});
