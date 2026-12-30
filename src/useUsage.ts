import { onScopeDispose, readonly, shallowRef, watch, type Ref } from "vue";
import { dockerUsage, type Server, type ServerState } from "./api";
import { startPolling } from "./polling";
import { addSample, type UsageHistory } from "./usage";
import { isWindowVisible } from "./windowVisible";

/**
 * Remembers what each open server uses, by its path. The states bring it for the servers without
 * Docker. Docker needs a second or two to measure a container, so it measures only the chosen one.
 */
export function useUsage(
  states: Readonly<Ref<ReadonlyMap<string, ServerState>>>,
  selected: Readonly<Ref<Server | undefined>>,
) {
  const histories = shallowRef<ReadonlyMap<string, UsageHistory>>(new Map());

  watch(states, (states) => {
    const next = new Map<string, UsageHistory>();
    for (const [path, { usage, state }] of states) {
      const history = histories.value.get(path);
      if (usage) {
        const sample = {
          time: Date.now(),
          memoryMb: usage.memoryMb,
          cpu: usage.cpuPermille === null ? null : usage.cpuPermille / 10,
          started: usage.started * 1000,
          limitMb: usage.limitMb,
        };
        next.set(path, addSample(history, sample));
      } else if (history && state !== "stopped") {
        next.set(path, history);
      }
    }
    histories.value = next;
  });

  async function measureContainer() {
    const server = selected.value;
    if (server?.runtime !== "docker" || states.value.get(server.path)?.state !== "running") return;
    const usage = await dockerUsage(server);
    // It can stop while Docker measures it
    if (states.value.get(server.path)?.state !== "running") return;
    const sample = {
      time: Date.now(),
      memoryMb: usage.memoryMb,
      cpu: usage.cpuPermille === null ? null : usage.cpuPermille / 10,
      started: Date.parse(usage.started),
      limitMb: usage.memoryLimitMb,
    };
    const history = addSample(histories.value.get(server.path), sample);
    histories.value = new Map(histories.value).set(server.path, history);
  }

  const polling = startPolling({ task: measureContainer, pause: 5000, isVisible: isWindowVisible });
  watch(() => selected.value?.path, polling.now);
  onScopeDispose(polling.stop);

  return readonly(histories);
}
