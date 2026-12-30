import { computed, onScopeDispose, shallowRef, watch, type Ref } from "vue";
import { sendCommand, type Server } from "./api";
import { ANSWER_MS, answerIn, splitAnswer } from "./commandAnswer";
import type { ConsoleLine } from "./useConsole";

export interface SentCommand {
  id: number;
  command: string;
  time: number;
  result:
    | { kind: "waiting" }
    /** `isGuess` when the answer comes from the log, together with other lines. */
    | { kind: "answered"; answer: string; isGuess: boolean }
    /** The user went away before the answer arrived in the log. */
    | { kind: "unknown" }
    | { kind: "failed"; error: unknown };
}

/** The commands that the app keeps for each server. */
const LIMIT = 200;
/** They stay while the app is open, also when the user looks at another tab or server. */
const sentByServer = shallowRef<ReadonlyMap<string, readonly SentCommand[]>>(new Map());
let nextId = 0;

function change(path: string, edit: (sent: readonly SentCommand[]) => readonly SentCommand[]) {
  const sent = edit(sentByServer.value.get(path) ?? []).slice(-LIMIT);
  sentByServer.value = new Map(sentByServer.value).set(path, sent);
}

function finish(path: string, id: number, result: SentCommand["result"]) {
  change(path, (sent) => sent.map((one) => (one.id === id ? { ...one, result } : one)));
}

/** Sends commands to a server and keeps each one with its answer. `lines` is the text of its
 * console, which has the answers of a server without RCON. */
export function useCommands(server: () => Server, lines: Readonly<Ref<readonly ConsoleLine[]>>) {
  const sent = computed(() => sentByServer.value.get(server().path) ?? []);
  /** The command that waits for its answer in the log. */
  let guess: { path: string; id: number; command: string; before: string | null } | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** The user looks at another tab, so the text of the console does not arrive here. */
  let isGone = false;

  function readLog() {
    if (!guess || guess.path !== server().path) return;
    const answer = answerIn(lines.value, guess.command, guess.before);
    if (answer) finish(guess.path, guess.id, { kind: "answered", answer, isGuess: true });
  }

  function endGuess(result: SentCommand["result"]) {
    clearTimeout(timer);
    if (!guess) return;
    const { path, id } = guess;
    guess = null;
    const isWaiting = sentByServer.value
      .get(path)
      ?.some((one) => one.id === id && one.result.kind === "waiting");
    if (isWaiting) finish(path, id, result);
  }

  watch(lines, readLog);
  onScopeDispose(() => {
    isGone = true;
    endGuess({ kind: "unknown" });
  });

  async function send(command: string) {
    const { path } = server();
    const id = nextId++;
    const before = lines.value[lines.value.length - 1]?.key ?? null;
    // Its answer would mix with the one of the new command
    endGuess({ kind: "unknown" });
    const one: SentCommand = { id, command, time: Date.now(), result: { kind: "waiting" } };
    change(path, (sent) => [...sent, one]);
    try {
      const answer = await sendCommand(server(), command);
      if (answer === null && isGone) {
        finish(path, id, { kind: "unknown" });
      } else if (answer === null) {
        endGuess({ kind: "unknown" });
        guess = { path, id, command: command.replace(/^\/+/, "").trim(), before };
        const nothing = { kind: "answered", answer: "", isGuess: true } as const;
        timer = setTimeout(() => endGuess(nothing), ANSWER_MS);
        readLog();
      } else {
        const text = splitAnswer(command, answer.trim());
        finish(path, id, { kind: "answered", answer: text, isGuess: false });
      }
    } catch (error) {
      finish(path, id, { kind: "failed", error });
    }
  }

  return { sent, send, clear: () => change(server().path, () => []) };
}
