import { expect, test } from "vitest";
import { answerIn, silenceOf, splitAnswer } from "./commandAnswer";
import { toLines } from "./useConsole";

const lines = (...texts: string[]) => toLines(texts, "a", 0);

test("finds the answer of a command between the other lines", () => {
  const log = lines(
    "[12:00:00] [Server thread/INFO]: before",
    "> list",
    "[12:00:01] [Server thread/INFO]: There are 1 of a max of 20 players online: Ana",
    "[12:00:01] [Server thread/INFO]: <Ana> hi",
    "[12:00:01] [Server thread/INFO]: [Not Secure] <Ana> hi",
    "[12:00:01] [Server thread/INFO]: Leo joined the game",
    "[12:00:01] [Worker-1/INFO]: chunk ready",
    "> save-off",
    "[12:00:02] [Server thread/INFO]: Automatic saving is now disabled",
  );
  expect(answerIn(log, "list")).toBe("There are 1 of a max of 20 players online: Ana");
  expect(answerIn(log, "tps")).toBe("");
});

test("reads the lines of Minecraft 26.3, which say that they are not of a player", () => {
  const log = lines(
    "> list",
    "[12:00:01] [Server thread/INFO]: System chat: Leo joined the game",
    "[12:00:01] [Server thread/INFO]: System chat: There are 1 of a max of 20 players online: Leo",
    "[12:00:01] [Server thread/INFO]: [Not Secure] <Leo> hi",
  );
  expect(answerIn(log, "list")).toBe("There are 1 of a max of 20 players online: Leo");
});

test("reads the lines of Forge, which have more brackets", () => {
  const log = lines(
    "> seed",
    "[30Dec2026 12:00:01.123] [Server thread/INFO] [net.minecraft.server.MinecraftServer/]: Seed: [42]",
  );
  expect(answerIn(log, "seed")).toBe("Seed: [42]");
});

test("does not take the answer of the same command from another time", () => {
  const log = lines(
    "> seed",
    "[12:00:01] [Server thread/INFO]: one",
    "> seed",
    "[12:00:01] [Server thread/INFO]: two",
  );
  expect(answerIn(log, "seed", log[1].key)).toBe("two");
  expect(answerIn(log.slice(0, 2), "seed", log[1].key)).toBe("");
});

test("a message of the user in the log is not an answer", () => {
  const log = lines(
    "> say hello",
    "[12:00:01] [Server thread/INFO]: [Not Secure] [Server] hello",
    "> tell Foo hello",
    "[12:00:02] [Server thread/INFO]: No player was found",
  );
  expect(answerIn(log, "say hello")).toBe("");
  expect(answerIn(log, "tell Foo hello")).toBe("No player was found");
});

test("explains why a command has no answer", () => {
  expect(silenceOf("say hello", false)).toBe("toChat");
  expect(silenceOf("/minecraft:tellraw @a {}", false)).toBe("toChat");
  expect(silenceOf("tell Ana hello", true)).toBe("maybeInLog");
  expect(silenceOf("saying", false)).toBe("unanswered");
  expect(silenceOf("function a:b", false)).toBe("unanswered");
  expect(silenceOf("function a:b", true)).toBe("maybeInLog");
});

test("separates the messages that RCON joins", () => {
  expect(splitAnswer("help", "/ban <a>/kick <a> [<b>]/tell <a|b>")).toBe(
    "/ban <a>\n/kick <a> [<b>]\n/tell <a|b>",
  );
  expect(splitAnswer("say a/b", "a/b")).toBe("a/b");
  expect(splitAnswer("nope", "Unknown command, see below for errornope<--[HERE]")).toBe(
    "Unknown command, see below for error\nnope<--[HERE]",
  );
});
