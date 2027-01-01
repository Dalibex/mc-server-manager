import {
  isCheckedBackup,
  isOwnBackup,
  type Backup,
  type Server,
  type ServerState,
} from "./api";
import { warningsOf, type Warning } from "./warnings";

/** What needs attention, by the name of its text. */
type Trouble =
  | Exclude<Warning, "tray.closedAlone">
  | "health.slow"
  | "health.cannotBackUp"
  | "health.noBackup"
  | "health.oldBackup";

/** The first one is the title: what can lose the world, what the players notice, and then the rest. */
const ORDER: Record<Trouble, number> = {
  "warning.savingIsOff": 0,
  "warning.recovered": 1,
  "health.slow": 2,
  "health.cannotBackUp": 3,
  "tray.backupFailed": 4,
  "health.noBackup": 5,
  "health.oldBackup": 6,
  "tray.restoreFailed": 7,
  "warning.docker": 8,
  "warning.action": 9,
};
/** The other ones already have their text above, or end with the server. */
const ALSO_STOPPED: readonly Trouble[] = [
  "health.cannotBackUp",
  "tray.backupFailed",
  "health.noBackup",
  "health.oldBackup",
];

/** One short delay can come from anything, such as a backup. */
const MANY_DELAYS = 2;
const LONG_DELAY = 10_000;
/** How long a world can run after its last backup. */
const OLD_BACKUP = 7 * 24 * 3_600_000;

/** Something that the card says, by the name of its text. The time is in milliseconds. */
export type Sentence =
  | { name: Exclude<Trouble, "health.oldBackup"> }
  | { name: "health.good" | "health.isOn" | "health.noDelays" }
  | { name: "health.turnSavingOn" | "health.restartToSave" }
  | { name: "health.delays" | "health.oldDelays" | "health.longDelay"; count: number }
  | {
      name: "health.oldBackup" | "health.backup" | "health.newerBackup" | "health.otherBackup";
      time: number;
    };

export interface Health {
  /** With `partly`, nothing seems wrong, but the app cannot know all of it. */
  mood: "good" | "partly" | "bad";
  title: Sentence;
  /** What else needs attention. */
  others: Sentence[];
  facts: Sentence[];
}

interface Known {
  server: Server;
  state: ServerState;
  /** The newest one first. It is null if the app could not look for them. */
  backups: readonly Backup[] | null;
  now: number;
  /** When a stopped server closed, if the app knows it. */
  closed: number | null;
  /** The last action of the user failed. */
  hasFailed: boolean;
  /** A new server has nothing to copy until it opens. */
  hasWorld: boolean;
  /** The user has just asked for a backup, and it could not begin. */
  cannotBackUp: boolean;
  /** They count minutes with players, so an old one only means that nobody has played. */
  hasAutomaticBackups: boolean;
}

const timeOf = ({ modified }: Backup) => modified * 1000;

function delayFacts(delays: ServerState["delays"]): Sentence[] {
  if (!delays) return [];
  const { recent, longestMs, sinceStart } = delays;
  if (recent === 1 && longestMs >= LONG_DELAY) {
    return [{ name: "health.longDelay", count: Math.floor(longestMs / 1000) }];
  }
  if (recent) return [{ name: "health.delays", count: recent }];
  if (sinceStart) return [{ name: "health.oldDelays", count: sinceStart }];
  return [{ name: "health.noDelays" }];
}

function backupFacts(backups: readonly Backup[], isOld: boolean): Sentence[] {
  const checked = backups.find(isCheckedBackup);
  if (!checked) {
    return backups.length ? [{ name: "health.otherBackup", time: timeOf(backups[0]) }] : [];
  }
  const foreign = backups.find((backup) => !isOwnBackup(backup));
  const isNewer = foreign && foreign.modified > checked.modified;
  return [
    // The title says it, or the line below
    ...(isOld ? [] : [{ name: "health.backup", time: timeOf(checked) } as const]),
    ...(isNewer ? [{ name: "health.newerBackup", time: timeOf(foreign) } as const] : []),
  ];
}

/** Whether a server is doing well, which needs a proof of each thing. It is null when there is nothing
 * to say: a stopped server where nothing needs attention, or one that says why it closed by itself.
 * While a server is changing, it only says what has already happened. */
export function healthOf(known: Known): Health | null {
  const { server, state, backups, now, closed, hasFailed, hasWorld, cannotBackUp } = known;
  const isRunning = state.state === "running";
  if (!isRunning && (state.state !== "stopped" || state.reason?.code === "closed")) {
    const [title, ...others]: Sentence[] = [
      ...(state.recovered ? [{ name: "warning.recovered" } as const] : []),
      ...(cannotBackUp ? [{ name: "health.cannotBackUp" } as const] : []),
    ];
    return title ? { mood: "bad", title, others, facts: [] } : null;
  }
  const delays = isRunning ? state.delays : null;
  const checked = backups?.find(isCheckedBackup);

  const isTrouble = (warning: Warning) => warning !== "tray.closedAlone";
  const found = new Set<Trouble>(warningsOf(state, hasFailed).filter(isTrouble));
  // An automatic one can be good after the one that failed
  if (checked && checked.modified > (state.result?.time ?? 0)) found.delete("tray.backupFailed");
  if (state.savingIsOff) found.add("warning.savingIsOff");
  if (delays && (delays.recent >= MANY_DELAYS || delays.longestMs >= LONG_DELAY)) {
    found.add("health.slow");
  }
  if (cannotBackUp) found.add("health.cannotBackUp");
  // Without the world, the app cannot create a backup, and the ones of the user can be elsewhere
  if (backups?.length === 0 && server.data !== null && (isRunning || hasWorld)) {
    found.add("health.noBackup");
  }
  // The world does not change while the server is off
  const lastRun = isRunning ? now : closed;
  if (checked && lastRun !== null && !known.hasAutomaticBackups) {
    if (lastRun - timeOf(checked) > OLD_BACKUP) found.add("health.oldBackup");
  }

  const troubles = [...found]
    .filter((name) => isRunning || ALSO_STOPPED.includes(name))
    .sort((one, other) => ORDER[one] - ORDER[other])
    .map((name): Sentence => {
      if (name !== "health.oldBackup") return { name };
      return { name, time: checked ? timeOf(checked) : now };
    });
  // Without a way to send commands, the app has no console for this server
  const wayToSave = state.control === "none" ? "health.restartToSave" : "health.turnSavingOn";
  const facts: Sentence[] = [
    ...(found.has("warning.savingIsOff") && isRunning ? [{ name: wayToSave } as const] : []),
    ...delayFacts(delays),
    ...backupFacts(backups ?? [], found.has("health.oldBackup")),
  ];

  const [title, ...others] = troubles;
  if (title) return { mood: "bad", title, others, facts };
  if (!isRunning) return null;
  return delays && checked && server.problem === null
    ? { mood: "good", title: { name: "health.good" }, others, facts }
    : { mood: "partly", title: { name: "health.isOn" }, others, facts };
}
