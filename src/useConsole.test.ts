import { expect, test, vi } from "vitest";
import { effectScope, shallowRef } from "vue";
import * as api from "./api";
import { isNoise, kindOf, toLines, useConsole } from "./useConsole";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./windowVisible", () => ({ isWindowVisible: async () => true }));

test("finds the level of a line, not of its text", () => {
  expect(kindOf("[12:00:00] [Server thread/INFO]: ERROR in the name of a player")).toBe("normal");
  expect(kindOf("[12:00:00] [Worker-1/WARN]: slow")).toBe("warning");
  expect(kindOf("[30dic2026 12:00:00.000] [main/ERROR] [mixin/]: failed")).toBe("error");
  expect(kindOf("> say ERROR")).toBe("command");
});

test("knows the lines that come from the commands of the user", () => {
  // Forge, vanilla and Paper write the start of the line in a different way
  const mine = [
    "[30dic2026 20:20:04.840] [Server thread/INFO] [net.minecraft.server.MinecraftServer/]: [Not Secure] [Rcon] Hola",
    "[12:00:00] [Server thread/INFO]: [Server] hello",
    "[12:00:00 INFO]: [Not Secure] [Server] hello",
    "[12:00:00] [Server thread/INFO]: [Rcon: Set the time to 1000]",
    "[11:07:45] [Server thread/INFO]: System chat: [Rcon: Set minecraft:overworld to 1000 tick(s)]",
    "[12:00:00] [Server thread/INFO]: [Not Secure] * Rcon waves",
  ];
  expect(mine.map(kindOf)).toEqual(mine.map(() => "mine"));
  const others = [
    "[12:00:00] [Server thread/INFO]: <Ana> [Rcon] hello",
    "[12:00:00] [Server thread/INFO]: [Not Secure] <Ana> [Server] hello",
    "[12:00:00] [Server thread/INFO]: [Ana: Set the time to 1000]",
    "[12:00:00] [Server thread/INFO]: Starting [Server] now",
  ];
  expect(others.map(kindOf)).toEqual(others.map(() => "normal"));
});

test("an error of Java keeps its level in all its lines", () => {
  const kinds = (texts: string[], before?: "error") =>
    toLines(texts, 1, 0, before).map(({ kind }) => kind);
  const error = [
    "[12:00:00] [main/ERROR]: Failed",
    "java.lang.IllegalStateException: wrong",
    "\tat net.minecraft.Recipe.load(Recipe.java:12)",
    "\t... 12 more",
    "Caused by: java.io.IOException",
    "[12:00:01] [main/INFO]: Ready",
    "java.lang.Error in the chat",
  ];
  expect(kinds(error)).toEqual(["error", "error", "error", "error", "error", "normal", "normal"]);
  // The rest of an error arrives later
  expect(kinds(["\tat a.b(C.java:1)"], "error")).toEqual(["error"]);
});

test("the log skips the lines about the RCON of the app", () => {
  const about = "[12:00:00] [RCON Listener #1/INFO]: Thread RCON Client /127.0.0.1 started";
  expect(isNoise(about)).toBe(true);
  expect(isNoise("[12:00:00] [Server thread/INFO]: <Ana> Thread RCON Client /127.0.0.1 started")).toBe(
    false,
  );
  expect(isNoise(about.replace("127.0.0.1", "10.0.0.7"))).toBe(false);
});

test("adds the new lines, and replaces them when the server or its console changes", async () => {
  vi.useFakeTimers();
  const server = (name: string) => ({ name, path: name }) as api.Server;
  const current = shallowRef(server("one"));
  const answers: api.ConsoleLines[] = [
    { id: 1, lines: ["a", "b"], next: 2 },
    { id: 1, lines: ["c"], next: 3 },
    { id: 2, lines: ["new start"], next: 1 },
  ];
  const ask = vi.spyOn(api, "consoleLines").mockImplementation(async () => {
    return answers.shift() ?? { id: 2, lines: [], next: 1 };
  });
  const scope = effectScope();
  const { lines } = scope.run(() => useConsole(() => current.value))!;
  const texts = () => lines.value.map((line) => line.text);

  await vi.advanceTimersByTimeAsync(0);
  expect(texts()).toEqual(["a", "b"]);
  await vi.advanceTimersByTimeAsync(300);
  expect(texts()).toEqual(["a", "b", "c"]);
  expect(ask).toHaveBeenLastCalledWith(current.value, 1, 2);
  expect(new Set(lines.value.map((line) => line.key)).size).toBe(3);
  await vi.advanceTimersByTimeAsync(300);
  expect(texts()).toEqual(["new start"]);

  answers.push({ id: 9, lines: ["other server"], next: 1 });
  current.value = server("two");
  await vi.advanceTimersByTimeAsync(0);
  expect(ask).toHaveBeenLastCalledWith(current.value, 0, 0);
  expect(texts()).toEqual(["other server"]);
  scope.stop();
  vi.useRealTimers();
});
