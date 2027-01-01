import { onScopeDispose, readonly, shallowRef, watch } from "vue";
import { consoleLines, type Server } from "./api";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

export interface ConsoleLine {
  /** Unique in the console, for the list. */
  key: string;
  text: string;
  /** `mine` is what the commands of the user write in the log, apart from the command itself. */
  kind: "command" | "mine" | "error" | "warning" | "normal";
}

/** The lines that the interface keeps, like the core. */
const LIMIT = 2000;

/** The game gives these names to RCON and to its own console: `[Rcon] hi`, `[Rcon: Set the time to
 * 1000]`, `* Server waves`. From Minecraft 26.3, the second one begins with `System chat: `. A program
 * that is not the app gets the same name through RCON. */
const MINE = /^(?:\[[^\]]*\] ?)+: (?:\[Not Secure\] |System chat: )?(?:\[(?:Rcon|Server)(?:\]|: )|\* (?:Rcon|Server) )/;

export function kindOf(text: string): ConsoleLine["kind"] {
  if (text.startsWith("> ")) return "command";
  if (MINE.test(text)) return "mine";
  // The level is in the first brackets, such as [12:00:00] [Server thread/WARN]
  const level = /^(?:\[[^\]]*\][: ]*){0,3}/.exec(text)?.[0] ?? "";
  if (/\b(?:ERROR|FATAL)\b/.test(level)) return "error";
  if (/\bWARN\b/.test(level)) return "warning";
  return "normal";
}

/** The game writes two lines for each command that arrives through RCON from this computer. */
export const isNoise = (text: string) =>
  /^\[[^\]]*\] \[RCON [^\]]*\].*: Thread RCON Client \/127\.0\.0\.1 (?:started|shutting down)$/.test(text);

/** An error of Java continues in lines without a level: `java.lang...`, `Caused by:`, `at ...`. */
const CONTINUES = /^(?:\s+at |\s*\.{3} \d+ more|Caused by: |\s+Suppressed: |[\w$.]+(?:Exception|Error)\b)/;

/** `before` is the kind of the line before the first one. */
export function toLines(
  texts: readonly string[],
  console: number | string,
  first: number,
  before: ConsoleLine["kind"] = "normal",
): ConsoleLine[] {
  let last = before;
  return texts.map((text, index) => {
    const isPart = (last === "error" || last === "warning") && CONTINUES.test(text);
    const kind = isPart ? last : kindOf(text);
    last = kind;
    return { key: `${console}-${first + index}`, text, kind };
  });
}

/** Follows the console of a server while somebody can see it. */
export function useConsole(server: () => Server) {
  const lines = shallowRef<readonly ConsoleLine[]>([]);
  const error = shallowRef<unknown>(null);
  let id = 0;
  let next = 0;

  async function update() {
    const asked = server();
    try {
      const news = await consoleLines(asked, id, next);
      // The user can choose another server while the answer arrives
      if (asked.path !== server().path) return;
      error.value = null;
      const isNew = news.id !== id;
      const first = news.next - news.lines.length;
      id = news.id;
      next = news.next;
      if (!isNew && !news.lines.length) return;
      const last = isNew ? undefined : lines.value[lines.value.length - 1];
      const added = toLines(news.lines, news.id, first, last?.kind);
      lines.value = (isNew ? added : [...lines.value, ...added]).slice(-LIMIT);
    } catch (reason) {
      if (asked.path === server().path) error.value = reason;
    }
  }

  const polling = startPolling({ task: update, pause: 300, isVisible: isWindowVisible });
  watch(
    () => server().path,
    () => {
      lines.value = [];
      error.value = null;
      id = 0;
      next = 0;
      polling.now();
    },
  );
  onScopeDispose(polling.stop);

  return { lines: readonly(lines), error: readonly(error), refresh: polling.now };
}
