import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import { ANSWER_MS } from "./commandAnswer";
import { useCommands } from "./useCommands";
import { toLines, type ConsoleLine } from "./useConsole";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

function open(path: string) {
  const server = { name: path, path } as api.Server;
  const lines = shallowRef<readonly ConsoleLine[]>([]);
  const scope = effectScope();
  const commands = scope.run(() => useCommands(() => server, lines))!;
  const results = () => commands.sent.value.map(({ result }) => result);
  return { ...commands, lines, results, close: () => scope.stop() };
}

test("keeps each command with its answer, also in another tab", async () => {
  const answer = vi.spyOn(api, "sendCommand").mockResolvedValue("nobody\n");
  const console = open("one");
  const sending = console.send("list");
  expect(console.results()).toEqual([{ kind: "waiting" }]);
  await sending;
  answer.mockRejectedValue("code:timeout");
  await console.send("seed");
  const both = [
    { kind: "answered", answer: "nobody", isGuess: false },
    { kind: "failed", error: "code:timeout" },
  ];
  expect(console.results()).toEqual(both);
  console.close();

  expect(open("one").results()).toEqual(both);
  expect(open("two").results()).toEqual([]);
});

test("without RCON, takes the answer from the log for a moment", async () => {
  vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const console = open("three");
  await console.send("/seed");
  expect(console.results()).toEqual([{ kind: "waiting" }]);
  const log = ["> seed", "[12:00:00] [Server thread/INFO]: Seed: [42]"];
  console.lines.value = toLines(log, 1, 0);
  await nextTick();
  const seed = { kind: "answered", answer: "Seed: [42]", isGuess: true };
  expect(console.results()).toEqual([seed]);

  // What arrives later is not the answer
  await vi.advanceTimersByTimeAsync(ANSWER_MS);
  console.lines.value = toLines([...log, "[12:00:09] [Server thread/INFO]: other"], 1, 0);
  await nextTick();
  expect(console.results()).toEqual([seed]);

  await console.send("quiet");
  await vi.advanceTimersByTimeAsync(ANSWER_MS);
  expect(console.results()[1]).toEqual({ kind: "answered", answer: "", isGuess: true });
});

test("the same command again does not get the old answer", async () => {
  vi.spyOn(api, "sendCommand").mockResolvedValue(null);
  const console = open("four");
  const old = ["> list", "[12:00:00] [Server thread/INFO]: Ana"];
  console.lines.value = toLines(old, 1, 0);
  await console.send("list");
  expect(console.results()).toEqual([{ kind: "waiting" }]);
  const now = [...old, "> list", "[13:00:00] [Server thread/INFO]: nobody"];
  console.lines.value = toLines(now, 1, 0);
  await nextTick();
  expect(console.results()).toEqual([{ kind: "answered", answer: "nobody", isGuess: true }]);

  // The user looks at another tab before the answer arrives
  await console.send("tps");
  const sending = console.send("late");
  console.close();
  await sending;
  await vi.advanceTimersByTimeAsync(ANSWER_MS);
  const [, tps, late] = open("four").results();
  expect([tps, late]).toEqual([{ kind: "unknown" }, { kind: "unknown" }]);
});
