import { onScopeDispose, shallowRef, watch } from "vue";
import { crashReport, type CrashReport, type Server } from "./api";

interface Options {
  server: () => Server;
  /** The last ones of its console. */
  lines: () => string;
  /** An action of the user is in progress. */
  busy: () => boolean;
  /** The app is about to start the server. */
  willStart: () => boolean;
}

/** Why a server closed by itself, or null until the app knows it. The server can close several times
 * with the same last lines, so this looks again when that can have happened. */
export function useCrashReport({ server, lines, busy, willStart }: Options) {
  const report = shallowRef<CrashReport | null>(null);
  /** An answer can arrive after the one of a later question. */
  let lastTurn = 0;
  async function load() {
    if (busy()) return;
    const turn = ++lastTurn;
    // Without a report, the last lines are still there
    const found = await crashReport(server()).catch(() => null);
    if (found && turn === lastTurn) report.value = found;
  }
  // A start can fail before the page sees it
  watch([lines, busy, willStart], load, { immediate: true });

  // Nobody looks at the server while the window is hidden. The page does not always notice that the
  // window was minimized, but then it gets the focus.
  const lookAgain = () => {
    if (!document.hidden) void load();
  };
  window.addEventListener("focus", lookAgain);
  document.addEventListener("visibilitychange", lookAgain);
  onScopeDispose(() => {
    window.removeEventListener("focus", lookAgain);
    document.removeEventListener("visibilitychange", lookAgain);
  });
  return report;
}
