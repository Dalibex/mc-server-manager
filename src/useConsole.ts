import { onScopeDispose, readonly, shallowRef, watch } from "vue";
import { consoleLines, type Server } from "./api";
import { startPolling } from "./polling";
import { isWindowVisible } from "./windowVisible";

export interface ConsoleLine {
  /** Unique in the console, for the list. */
  key: string;
  text: string;
  kind: "command" | "error" | "warning" | "normal";
}

/** The lines that the interface keeps, like the core. */
const LIMIT = 2000;

export function kindOf(text: string): ConsoleLine["kind"] {
  if (text.startsWith("> ")) return "command";
  // The level is in the first brackets, such as [12:00:00] [Server thread/WARN]
  const level = /^(?:\[[^\]]*\][: ]*){0,3}/.exec(text)?.[0] ?? "";
  if (/\b(?:ERROR|FATAL)\b/.test(level)) return "error";
  if (/\bWARN\b/.test(level)) return "warning";
  return "normal";
}

/** Follows the console of a server while somebody can see it. */
export function useConsole(server: () => Server) {
  const lines = shallowRef<readonly ConsoleLine[]>([]);
  const error = shallowRef<string | null>(null);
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
      const added = news.lines.map((text, index) => ({
        key: `${news.id}-${first + index}`,
        text,
        kind: kindOf(text),
      }));
      lines.value = (isNew ? added : [...lines.value, ...added]).slice(-LIMIT);
    } catch (reason) {
      if (asked.path === server().path) error.value = String(reason);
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
