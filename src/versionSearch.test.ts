import { expect, test } from "vitest";
import { findVersions } from "./versionSearch";

const all = ["26.1.2", "26.1", "1.21.2", "1.21", "1.20.6", "1.12.2", "1.2.5"];

test("without a search, every version is there", () => {
  expect(findVersions(all, "  ")).toEqual(all);
});

test("the version that the user means goes first", () => {
  expect(findVersions(all, "1.2")).toEqual(["1.2.5", "1.21.2", "1.21", "1.20.6", "26.1.2"]);
  expect(findVersions(all, " 1.21 ")).toEqual(["1.21", "1.21.2"]);
  expect(findVersions(all, "26")).toEqual(["26.1.2", "26.1"]);
  expect(findVersions(all, "1.6")).toEqual([]);
});

test("a test version has letters", () => {
  const snapshots = ["26.5-snapshot-1", "26.4-rc-1", "24w14potato"];
  expect(findVersions(snapshots, "RC")).toEqual(["26.4-rc-1"]);
  expect(findVersions(snapshots, "24w")).toEqual(["24w14potato"]);
});
