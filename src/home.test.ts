import { expect, test } from "vitest";
import type { ServerState } from "./api";
import { isOn, namesOf, summaryOf } from "./home";

const state = (name: string, more: object = {}) =>
  ({ state: name, reason: null, port: null, players: null, ...more }) as ServerState;
const players = (online: number, ...names: string[]) => ({ players: { online, max: 9, names } });

test("only a server with a process is on", () => {
  for (const name of ["running", "starting", "stopping"]) expect(isOn(state(name))).toBe(true);
  expect(isOn(state("stopped"))).toBe(false);
  expect(isOn(undefined)).toBe(false);
  expect(isOn(state("unknown", { reason: { code: "dockerMissing" } }))).toBe(false);
  expect(isOn(state("unknown", { reason: { code: "hiddenJava" }, port: 25565 }))).toBe(false);
  // It was running, and it does not answer
  expect(isOn(state("unknown", { reason: { code: "notResponding" }, port: 25565 }))).toBe(true);
});

test("counts the players of the servers that run", () => {
  const states = [state("running", players(3)), state("running"), state("stopping", players(2))];
  expect(summaryOf(states)).toEqual({ running: 2, playing: 3, areAllOff: false });
});

test("says that all are off only when it knows it of each one", () => {
  expect(summaryOf([state("stopped"), state("stopped")]).areAllOff).toBe(true);
  expect(summaryOf([state("stopped"), undefined]).areAllOff).toBe(false);
  const hidden = state("unknown", { reason: { code: "hiddenJava" } });
  expect(summaryOf([state("stopped"), hidden]).areAllOff).toBe(false);
});

test("does not show the players who hide their name as if they had one", () => {
  const names = ["Anonymous Player", "Ana", "Anonymous Player", "Ana"];
  expect(namesOf(state("running", players(4, ...names)))).toEqual(["Ana"]);
});
