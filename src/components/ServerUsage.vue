<script setup lang="ts">
import { computed, onScopeDispose, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { dockerUsage, type Server, type ServerState } from "../api";
import { useGigabytes } from "../gigabytes";
import { startPolling } from "../polling";
import { isWindowVisible } from "../windowVisible";

/** Only for a server that is running. */
const { server, state } = defineProps<{ server: Server; state: ServerState }>();
const { t } = useI18n();
const gigabytes = useGigabytes();

const now = shallowRef(Date.now());
const container = shallowRef<{ memoryMb: number | null; started: number } | null>(null);

async function update() {
  now.value = Date.now();
  if (server.runtime !== "docker") return;
  const path = server.path;
  const usage = await dockerUsage(server);
  if (path !== server.path) return;
  container.value = { memoryMb: usage.memoryMb, started: Date.parse(usage.started) };
}

const polling = startPolling({ task: update, pause: 5000, isVisible: isWindowVisible });
watch(
  () => server.path,
  () => {
    container.value = null;
    polling.now();
  },
);
onScopeDispose(polling.stop);

const memoryMb = computed(() => state.usage?.memoryMb ?? container.value?.memoryMb);
const minutes = computed(() => {
  const started = state.usage ? state.usage.started * 1000 : container.value?.started;
  return started ? Math.max(0, Math.floor((now.value - started) / 60_000)) : null;
});
const uptime = computed(() => {
  if (minutes.value === null) return null;
  const hours = Math.floor(minutes.value / 60);
  return hours
    ? t("usage.hours", { hours, minutes: minutes.value % 60 })
    : t("usage.minutes", { minutes: minutes.value });
});
const names = computed(() => state.players?.names.join(", "));
</script>

<template>
  <dl class="grid gap-3 sm:grid-cols-3">
    <div class="rounded-xl bg-raised p-4">
      <dt class="text-sm text-muted">{{ t("usage.players") }}</dt>
      <dd class="text-lg font-medium">
        {{ state.players ? `${state.players.online} / ${state.players.max}` : "–" }}
      </dd>
      <dd v-if="names" class="text-sm break-words text-muted">{{ names }}</dd>
    </div>
    <div class="rounded-xl bg-raised p-4">
      <dt class="text-sm text-muted">{{ t("usage.memory") }}</dt>
      <dd class="text-lg font-medium">{{ memoryMb ? gigabytes(memoryMb) : "–" }}</dd>
    </div>
    <div class="rounded-xl bg-raised p-4">
      <dt class="text-sm text-muted">{{ t("usage.time") }}</dt>
      <dd class="text-lg font-medium">{{ uptime ?? "–" }}</dd>
    </div>
  </dl>
</template>
