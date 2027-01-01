<script setup lang="ts">
import { computed, onScopeDispose, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import { dayOf } from "../day";
import type { OnlinePlayer } from "../players";
import { insideNow, type Inside } from "../playersNow";
import { durationText, type Range } from "../usage";
import { useUsage } from "../useUsage";
import PlayersNow from "./PlayersNow.vue";
import UsageCharts from "./UsageCharts.vue";

const { server, state, online, onlineCount, total } = defineProps<{
  server: Server;
  state: ServerState | undefined;
  /** The connected players whose name the app knows. */
  online: readonly OnlinePlayer[];
  /** How many there are, if the server tells it. */
  onlineCount: number | null;
  /** How long the world has run, as text. */
  total: string | null;
}>();
/** It stays when the user chooses another server. */
const range = defineModel<Range>("range", { required: true });
const { t, d } = useI18n();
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
const since = computed(() => {
  if (!open.value) return null;
  const { started } = open.value;
  const day = dayOf(started, now.value);
  return t(`home.since.${day}`, { time: d(started, day === "earlier" ? "long" : "hour") });
});
const isRunning = computed(() => state?.state === "running");
const inside = computed<Inside>((before) =>
  insideNow(before, { state, online, count: onlineCount }, now.value),
);
/** A closed server has its last hours, if the app was open. */
const chart = computed(() =>
  view.value && (isRunning.value || view.value.points.length) ? view.value : null,
);
</script>

<template>
  <div v-if="isRunning || chart" class="@container">
    <div
      class="grid grid-cols-[minmax(0,1fr)] gap-5"
      :class="{ '@4xl:grid-cols-[18rem_minmax(0,1fr)]': isRunning && inside.players.length }"
    >
      <PlayersNow v-if="isRunning" :inside="inside" :now="now" />
      <UsageCharts v-if="chart" v-model:range="range" :view="chart" :open="open" />
    </div>
  </div>
  <dl v-if="isRunning || total" class="grid gap-3" :class="{ 'sm:grid-cols-2': isRunning && total }">
    <div v-if="isRunning" class="rounded-xl bg-raised p-4">
      <dt class="text-sm text-muted">{{ t("usage.time") }}</dt>
      <dd class="text-lg font-medium tabular-nums">{{ uptime ?? "–" }}</dd>
      <dd v-if="since" class="text-sm text-muted first-letter:uppercase">{{ since }}</dd>
    </div>
    <div v-if="total" class="rounded-xl bg-raised p-4">
      <dt class="text-sm text-muted">{{ t("times.total") }}</dt>
      <dd class="text-lg font-medium tabular-nums">{{ total }}</dd>
      <dd class="text-sm text-muted">{{ t("times.totalText") }}</dd>
    </div>
  </dl>
</template>
