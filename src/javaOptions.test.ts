import { expect, test } from "vitest";
import {
  addOption,
  isBroken,
  JAVA_OPTIONS,
  optionState,
  removeOption,
  repeatedCollectors,
  repairOption,
  type JavaSetup,
} from "./javaOptions";

const [g1, zgc, deduplication, compactHeaders] = JAVA_OPTIONS;
const setup = (changes: Partial<JavaSetup>): JavaSetup => ({
  args: "",
  fileArgs: "",
  java: 21,
  ...changes,
});

test("adds and removes an option without touching what the user wrote", () => {
  const args = addOption(deduplication, setup({ args: "-Dname=me" }));
  expect(args).toBe("-Dname=me -XX:+UseStringDeduplication");
  expect(optionState(deduplication, setup({ args })).kind).toBe("on");
  expect(removeOption(deduplication, args)).toBe("-Dname=me");
});

test("one collector replaces another, because Java does not start with two", () => {
  const withG1 = addOption(g1, setup({ args: "-Dname=me" }));
  const args = addOption(zgc, setup({ args: withG1 }));
  expect(args).toBe(
    "-Dname=me -XX:+UnlockExperimentalVMOptions -XX:+UseZGC -XX:+ZGenerational",
  );
  expect(addOption(zgc, setup({ args: "-XX:+UseSerialGC", java: 25 }))).toBe("-XX:+UseZGC");
});

test("respects the collector of the modpack", () => {
  const fileArgs = "-Xmx8G -XX:+UseG1GC";
  expect(optionState(g1, setup({ fileArgs })).kind).toBe("inFile");
  expect(optionState(zgc, setup({ fileArgs }))).toEqual({
    kind: "otherInFile",
    collector: "-XX:+UseG1GC",
  });
  expect(optionState(zgc, setup({ fileArgs, args: "-XX:+UseZGC" })).kind).toBe("broken");
  expect(repairOption(zgc, setup({ fileArgs, args: "-XX:+UseZGC" }))).toBe("");
});

test("offers only what this Java knows", () => {
  expect(optionState(compactHeaders, setup({}))).toEqual({ kind: "needsJava", since: 25 });
  expect(optionState(compactHeaders, setup({ java: 25 })).kind).toBe("off");
  expect(optionState(zgc, setup({ java: null })).kind).toBe("off");
});

test("repairs the options after a change of Java", () => {
  const args = addOption(zgc, setup({ args: "-Dname=me" }));
  const newer = setup({ args, java: 26 });
  expect(optionState(zgc, newer).kind).toBe("broken");
  expect(repairOption(zgc, newer)).toBe("-Dname=me -XX:+UseZGC");
  const older = setup({ args: "-XX:+UseCompactObjectHeaders", java: 21 });
  expect(optionState(compactHeaders, older).kind).toBe("broken");
  expect(repairOption(compactHeaders, older)).toBe("");
});

test("removes the flags of G1 that have other values, but not the one that unlocks the rest", () => {
  const args =
    "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=40 -XX:G1MaxNewSizePercent=50 -XX:+MyExperiment";
  expect(optionState(g1, setup({ args })).kind).toBe("on");
  expect(removeOption(g1, args)).toBe("-XX:+UnlockExperimentalVMOptions -XX:+MyExperiment");
  expect(addOption(zgc, setup({ args, java: 25 }))).toBe(
    "-XX:+UnlockExperimentalVMOptions -XX:+MyExperiment -XX:+UseZGC",
  );
  // It is there already, and must come before the flags that need it
  const again = addOption(g1, setup({ args }));
  expect(again.match(/UnlockExperimentalVMOptions/g)).toHaveLength(1);
  expect(again.indexOf("Unlock")).toBeLessThan(again.indexOf("G1NewSizePercent"));
});

test("notices two collectors, wherever they are", () => {
  expect(isBroken(setup({ args: "-XX:+UseG1GC -XX:+UseSerialGC" }))).toBe(true);
  expect(isBroken(setup({ args: "-XX:+UseG1GC", fileArgs: "-XX:+UseG1GC" }))).toBe(false);
  const two = setup({ args: "-XX:+UseSerialGC -XX:+UseParallelGC", java: 25 });
  expect(addOption(zgc, two)).toBe("-XX:+UseZGC");
  expect(repeatedCollectors(two)).toEqual(["-XX:+UseSerialGC", "-XX:+UseParallelGC"]);
  expect(isBroken(two)).toBe(true);

  // The one of the modpack stays, so all the others have to go
  const fileArgs = "-XX:+UseG1GC";
  for (const args of ["-XX:+UseG1GC -XX:+UseSerialGC", "-XX:+UseZGC -XX:+UseSerialGC"]) {
    const option = args.includes("ZGC") ? zgc : g1;
    const repaired = repairOption(option, setup({ args, fileArgs }));
    expect(repaired).toBe("");
    expect(isBroken(setup({ args: repaired, fileArgs }))).toBe(false);
  }
});
