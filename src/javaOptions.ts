interface JavaOption {
  id: "g1" | "zgc" | "deduplication" | "compactHeaders";
  /** Java does not start with two garbage collectors. */
  isCollector: boolean;
  /** The first Java that knows it. */
  since: number;
  /** What to write for a version of Java. The first one tells whether the option is on. */
  flags: (java: number) => readonly string[];
}

/** Java refuses the experimental flags without it, also the ones that the user wrote. It does
 * nothing on its own, so the guide adds it but never removes it. */
const UNLOCK = "-XX:+UnlockExperimentalVMOptions";
/** The values that the Paper project recommends: https://docs.papermc.io/paper/aikars-flags */
const G1 = [
  "-XX:+UseG1GC",
  UNLOCK,
  "-XX:+AlwaysPreTouch",
  "-XX:+DisableExplicitGC",
  "-XX:+PerfDisableSharedMem",
  "-XX:G1HeapRegionSize=8M",
  "-XX:G1MaxNewSizePercent=40",
  "-XX:G1MixedGCCountTarget=4",
  "-XX:G1MixedGCLiveThresholdPercent=90",
  "-XX:G1NewSizePercent=30",
  "-XX:G1RSetUpdatingPauseTimePercent=5",
  "-XX:G1ReservePercent=20",
  "-XX:InitiatingHeapOccupancyPercent=15",
  "-XX:MaxTenuringThreshold=1",
  "-XX:SurvivorRatio=32",
];
/** Java 21 and 22 need it to use the good version of ZGC. Java 26 does not start with it. */
const GENERATIONAL = "-XX:+ZGenerational";

/** Checked with Java 17 and 21 to 27: each one starts with the flags that it gets here. */
export const JAVA_OPTIONS: readonly JavaOption[] = [
  { id: "g1", isCollector: true, since: 8, flags: () => G1 },
  {
    id: "zgc",
    isCollector: true,
    since: 21,
    flags: (java) => ["-XX:+UseZGC", ...(java < 23 ? [GENERATIONAL] : [])],
  },
  {
    id: "deduplication",
    isCollector: false,
    since: 17,
    flags: () => ["-XX:+UseStringDeduplication"],
  },
  {
    id: "compactHeaders",
    isCollector: false,
    since: 25,
    flags: () => ["-XX:+UseCompactObjectHeaders"],
  },
];

const wordsOf = (args: string) => args.split(/\s+/).filter(Boolean);
const isCollector = (word: string) => /^-XX:\+Use\w+GC$/.test(word);
const collectorsIn = (args: string) => new Set(wordsOf(args).filter(isCollector));
/** The name of a flag, without its value: `-XX:+UseZGC` and `-XX:-UseZGC` have the same one. */
const nameOf = (word: string) => word.replace(/^-XX:[+-]?/, "-XX:").replace(/=.*/, "");

/** Every flag that an option can have written, for any Java. */
const allFlags = (option: JavaOption) =>
  option.id === "zgc" ? option.flags(21) : option.flags(option.since);

export type OptionState =
  | { kind: "on" | "off" }
  /** The modpack brings it in its own file. */
  | { kind: "inFile" }
  /** The file of the modpack has another collector. */
  | { kind: "otherInFile"; collector: string }
  | { kind: "needsJava"; since: number }
  /** It is on, but Java would not start with what is written. */
  | { kind: "broken" };

export interface JavaSetup {
  /** What the user wrote. */
  args: string;
  /** The options in the file of the modpack. */
  fileArgs: string;
  /** The main version of the Java that the server uses. */
  java: number | null;
}

export function optionState(option: JavaOption, { args, fileArgs, java }: JavaSetup): OptionState {
  const words = wordsOf(args);
  const [main] = option.flags(java ?? option.since);
  if (words.includes(main)) {
    const isTooOld = java !== null && java < option.since;
    const hasOldFlag = option.id === "zgc" && (java ?? 0) > 25 && words.includes(GENERATIONAL);
    const hasTwo = option.isCollector && collectorsIn(`${args} ${fileArgs}`).size > 1;
    return { kind: isTooOld || hasOldFlag || hasTwo ? "broken" : "on" };
  }
  if (wordsOf(fileArgs).includes(main)) return { kind: "inFile" };
  const [collector] = option.isCollector ? collectorsIn(fileArgs) : [];
  if (collector) return { kind: "otherInFile", collector };
  if (java !== null && java < option.since) return { kind: "needsJava", since: option.since };
  return { kind: "off" };
}

/** Takes out the flags of an option, also with other values. The rest stays as it was. */
export function removeOption(option: JavaOption, args: string): string {
  const names = new Set(allFlags(option).map(nameOf));
  names.delete(nameOf(UNLOCK));
  return wordsOf(args)
    .filter((word) => !names.has(nameOf(word)))
    .join(" ");
}

/** Also takes out the other collectors, if the option is one. */
function makeRoom(option: JavaOption, args: string): string {
  let rest = removeOption(option, args);
  if (!option.isCollector) return rest;
  for (const other of JAVA_OPTIONS) if (other.isCollector) rest = removeOption(other, rest);
  return wordsOf(rest)
    .filter((word) => !isCollector(word))
    .join(" ");
}

/** A new collector replaces the other ones. */
export function addOption(option: JavaOption, { args, java }: JavaSetup): string {
  const rest = makeRoom(option, args);
  const words = wordsOf(rest);
  const added = option.flags(java ?? option.since).filter((flag) => !words.includes(flag));
  return [...words, ...added].join(" ");
}

/** Leaves only what this Java accepts. */
export function repairOption(option: JavaOption, setup: JavaSetup): string {
  const args = makeRoom(option, setup.args);
  const { kind } = optionState(option, { ...setup, args });
  return kind === "off" ? addOption(option, { ...setup, args }) : args;
}

/** The collectors, if there is more than one. */
export function repeatedCollectors({ args, fileArgs }: JavaSetup): string[] {
  const collectors = [...collectorsIn(`${fileArgs} ${args}`)];
  return collectors.length > 1 ? collectors : [];
}

/** Whether the server would not start with what is written. */
export const isBroken = (setup: JavaSetup) =>
  repeatedCollectors(setup).length > 0 ||
  JAVA_OPTIONS.some((option) => optionState(option, setup).kind === "broken");
