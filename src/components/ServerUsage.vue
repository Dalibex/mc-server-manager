<script setup lang="ts">
import { computed, onScopeDispose, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import type { ServerState } from "../api";
import { useGigabytes } from "../gigabytes";
import { durationText, pointsOf, topOf, type UsageHistory } from "../usage";
import UsageChart from "./UsageChart.vue";

/** Only for a server that is running. */
const { state, history } = defineProps<{
  state: ServerState;
  history: UsageHistory | undefined;
}>();
const { t, n } = useI18n();
const gigabytes = useGigabytes();

const now = shallowRef(Date.now());
const timer = setInterval(() => {
  if (!document.hidden) now.value = Date.now();
}, 1000);
onScopeDispose(() => clearInterval(timer));

const memory = computed(() => pointsOf(history?.samples ?? [], "memoryMb"));
const processor = computed(() => pointsOf(history?.samples ?? [], "cpu"));
const limitMb = computed(() => history?.limitMb ?? null);
/** Java uses some more memory than its limit, which is only for the game. */
const memoryTop = computed(() => {
  const peak = Math.max(1, ...memory.value.map(({ value }) => value));
  return Math.max(peak, limitMb.value ?? Math.ceil(peak / 1024) * 1024);
});

const uptime = computed(() => (history ? durationText(now.value - history.started) : null));
const names = computed(() => state.players?.names.join(", "));
const percent = (value: number) => n(value / 100, "percent");
</script>

<template>
  <div class="grid gap-3">
    <dl class="grid gap-3 sm:grid-cols-2">
      <div class="rounded-xl bg-raised p-4">
        <dt class="text-sm text-muted">{{ t("usage.players") }}</dt>
        <dd class="text-lg font-medium tabular-nums">
          {{ state.players ? `${state.players.online} / ${state.players.max}` : "–" }}
        </dd>
        <dd v-if="names" class="text-sm break-words text-muted">{{ names }}</dd>
      </div>
      <div class="rounded-xl bg-raised p-4">
        <dt class="text-sm text-muted">{{ t("usage.time") }}</dt>
        <dd class="text-lg font-medium tabular-nums">{{ uptime ?? "–" }}</dd>
      </div>
    </dl>
    <div class="grid gap-3 sm:grid-cols-2">
      <UsageChart
        class="text-chart-processor"
        :title="t('usage.processor')"
        :points="processor"
        :max="topOf(processor)"
        :note="t('usage.wholeComputer')"
        :format="percent"
      />
      <UsageChart
        class="text-chart-memory"
        :title="t('usage.memory')"
        :points="memory"
        :max="memoryTop"
        :note="limitMb ? t('usage.limit', { memory: gigabytes(limitMb) }) : undefined"
        :format="gigabytes"
      />
    </div>
  </div>
</template>
