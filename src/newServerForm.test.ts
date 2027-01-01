import { expect, test } from "vitest";
import type { GameVersions, Proposal } from "./api";
import { emptyForm, planOf, versionOf, type NewServerForm } from "./newServerForm";

const versions: GameVersions = {
  releases: ["26.4.1", "26.4", "1.21.11", "1.12.2"],
  snapshots: ["26.5-snapshot-1"],
  protected: ["1.12.2"],
};
const proposal: Proposal = { memoryMb: 4096, totalMb: 32000, port: 25566 };
const form = (changes: Partial<NewServerForm> = {}) => ({ ...emptyForm(), ...changes });

test("follows the newest version when the list changes", () => {
  expect(versionOf(form(), null)).toBeNull();
  expect(versionOf(form(), versions)).toBe("26.4.1");
  expect(versionOf(form(), { ...versions, releases: ["26.5", "26.4.1"] })).toBe("26.5");
});

test("a version counts only while Mojang has it", () => {
  expect(versionOf(form({ version: "1.12.2" }), versions)).toBe("1.12.2");
  expect(versionOf(form({ version: "26.5-snapshot-1" }), versions)).toBe("26.5-snapshot-1");
  expect(versionOf(form({ version: "1.1" }), versions)).toBeNull();
});

test("without a change, the plan has what the app proposes", () => {
  expect(planOf(form({ name: "New" }), versions, proposal)).toEqual({
    name: "New",
    version: "26.4.1",
    memoryMb: 4096,
    port: 25566,
    acceptsEula: false,
  });
});

test("the plan has what the user chose", () => {
  const chosen = form({ memoryMb: 2048, port: " 25600 ", acceptsEula: true });
  expect(planOf(chosen, versions, proposal)).toMatchObject({
    memoryMb: 2048,
    port: 25600,
    acceptsEula: true,
  });
});

test("there is no plan while something is missing or wrong", () => {
  expect(planOf(form(), null, proposal)).toBeNull();
  expect(planOf(form(), versions, null)).toBeNull();
  for (const port of ["", "0", "65535", "abc", "1.5"]) {
    expect(planOf(form({ port }), versions, proposal), port).toBeNull();
  }
  expect(planOf(form(), versions, { ...proposal, port: null })).toBeNull();
});
