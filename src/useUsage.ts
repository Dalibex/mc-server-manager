import { computed, onScopeDispose, shallowRef, watch, type Ref } from "vue";
import {
  dockerUsage,
  usageHistory,
  type Server,
  type ServerState,
  type UsageHistory,
} from "./api";
import { startPolling } from "./polling";
import type { Range } from "./usage";
import { isWindowVisible } from "./windowVisible";

/** How the server is now. The start is in milliseconds, and the processor in thousandths. */
export interface Open {
  started: number;
  limitMb: number | null;
  memoryMb: number | null;
  cpuPermille: number | null;
}

/** The history, with the minutes that it covers. The range can be another one already. */
export interface UsageView extends UsageHistory {
  minutes: Range;
}

/**
 * What one server uses, and what it used before. The core measures the servers without Docker with
 * each check. Docker needs a second or two, so it measures only the server on the screen.
 */
export function useUsage(
  server: () => Server,
  state: () => ServerState | undefined,
  range: Readonly<Ref<Range>>,
) {
  const view = shallowRef<UsageView | null>(null);
  const container = shallowRef<Open | null>(null);
  const isRunning = () => state()?.state === "running";

  async function readHistory() {
    const asked = server();
    const minutes = range.value;
    const history = await usageHistory(asked, minutes);
    if (asked.path === server().path) view.value = { ...history, minutes };
  }

  async function measureContainer() {
    const asked = server();
    if (asked.runtime !== "docker" || !isRunning()) return;
    // An old measure would look like the one of now
    const usage = await dockerUsage(asked).catch(() => null);
    if (asked.path !== server().path) return;
    container.value = usage && {
      started: Date.parse(usage.started),
      limitMb: usage.memoryLimitMb,
      memoryMb: usage.memoryMb,
      cpuPermille: usage.cpuPermille,
    };
  }

  // Docker is slow, so the history does not wait for it
  const reading = startPolling({ task: readHistory, pause: 2000, isVisible: isWindowVisible });
  const measuring = startPolling({
    task: measureContainer,
    pause: 5000,
    isVisible: isWindowVisible,
  });
  watch(range, reading.now);
  watch([() => server().path, () => state()?.state], ([path], [before]) => {
    if (path !== before) view.value = null;
    // Another start, or another server
    container.value = null;
    reading.now();
    measuring.now();
  });
  onScopeDispose(() => {
    reading.stop();
    measuring.stop();
  });

  const open = computed<Open | null>(() => {
    if (!isRunning()) return null;
    const usage = state()?.usage;
    return usage ? { ...usage, started: usage.started * 1000 } : container.value;
  });
  return { view, open };
}
