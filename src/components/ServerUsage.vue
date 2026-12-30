<script setup lang="ts">
import { computed, onScopeDispose, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import { durationText, type Range } from "../usage";
import { useUsage } from "../useUsage";
import UsageCharts from "./UsageCharts.vue";

const { server, state } = defineProps<{
  server: Server;
  state: ServerState | undefined;
  /** The connected players. */
  names: string;
}>();
/** It stays when the user chooses another server. */
const range = defineModel<Range>("range", { required: true });
const { t } = useI18n();
const { view, open } = useUsage(
  () => server,
  () => state,
  range,
);

const now = shallowRef(Date.now());
const timer = setInterval(() => {
  if (!document.hidden) now.value = Date.now();
}, 1000);
onScopeDispose(() => clearInterval(timer));
const uptime = computed(() => (open.value ? durationText(now.value - open.value.started) : null));
const isRunning = computed(() => state?.state === "running");
</script>

<template>
  <dl v-if="isRunning" class="grid gap-3 sm:grid-cols-2">
    <div class="rounded-xl bg-raised p-4">
      <dt class="text-sm text-muted">{{ t("usage.players") }}</dt>
      <dd class="text-lg font-medium tabular-nums">
        {{ state?.players ? `${state.players.online} / ${state.players.max}` : "–" }}
      </dd>
      <dd v-if="names" class="text-sm break-words text-muted">{{ names }}</dd>
    </div>
    <div class="rounded-xl bg-raised p-4">
      <dt class="text-sm text-muted">{{ t("usage.time") }}</dt>
      <dd class="text-lg font-medium tabular-nums">{{ uptime ?? "–" }}</dd>
    </div>
  </dl>
  <!-- A closed server has its last hours, if the app was open -->
  <UsageCharts
    v-if="view && (isRunning || view.points.length)"
    v-model:range="range"
    :view="view"
    :open="open"
  />
</template>
