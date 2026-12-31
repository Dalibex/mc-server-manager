import type { ConsoleLine } from "./useConsole";

/** Without RCON, the answer has to come from the main thread of the game, and in this time. */
export const ANSWER_MS = 1500;

/** What a player writes also comes from the main thread: `<Ana> hi`, `[Not Secure] <Ana> hi`. */
const CHAT = /^(?:\[Not Secure\] )?<[^>]+> /;
const NEWS = /^\S+ (?:joined|left) the game$/;

/**
 * Finds the answer of a command in the text of the server. It is a guess: a message that the game
 * writes at the same moment looks the same. `before` is the key of the last line when the user sent
 * the command, because the same command can be there from another time.
 */
export function answerIn(
  lines: readonly ConsoleLine[],
  command: string,
  before: string | null = null,
): string {
  const news = lines.slice(lines.findIndex(({ key }) => key === before) + 1);
  const start = news.findIndex(({ text }) => text === `> ${command}`);
  if (start === -1) return "";
  const rest = news.slice(start + 1);
  const end = rest.findIndex(({ kind }) => kind === "command");
  return rest
    .slice(0, end === -1 ? undefined : end)
    .flatMap(({ text, kind }) => {
      if (kind === "mine") return [];
      const message = /^(?:\[[^\]]*\] ?)*\[Server thread\/\w+\](?: ?\[[^\]]*\])*: (.*)$/.exec(text)?.[1];
      return !message || CHAT.test(message) || NEWS.test(message) ? [] : [message];
    })
    .join("\n");
}

const TO_CHAT = /^\/?(?:minecraft:)?(?:say|me|tell|msg|w|tellraw)(?:\s|$)/;

/** Why a command has no answer. The game always answers a command that is wrong, but without RCON
 * the app can miss it. */
export function silenceOf(command: string, isGuess: boolean) {
  if (TO_CHAT.test(command)) return "toChat";
  return isGuess ? "maybeInLog" : "unanswered";
}

/** RCON joins the messages of an answer in one line, such as `/ban <name>/kick <name>`. */
export function splitAnswer(command: string, answer: string): string {
  const text = answer.replace(/(?<=see below for error)(?=\S)/, "\n");
  return /^\/?(?:help|\?)(?:\s|$)/.test(command) ? text.replace(/(?<=\S)(?=\/[a-z])/g, "\n") : text;
}
