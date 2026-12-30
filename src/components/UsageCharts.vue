<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import { useGigabytes } from "../gigabytes";
import { minutesOf, pointsOf, RANGES, rangeText, topOf, type Range } from "../usage";
import type { Open, UsageView } from "../useUsage";
import UsageChart from "./UsageChart.vue";

const { view, open } = defineProps<{
  view: UsageView;
  /** Without it, the server is closed. */
  open: Open | null;
}>();
const range = defineModel<Range>("range", { required: true });
const { t, n } = useI18n();
const gigabytes = useGigabytes();
const id = useId();

const memory = computed(() => pointsOf(view.points, "memory"));
const processor = computed(() => pointsOf(view.points, "cpu"));
/** Java uses some more memory than its limit, which is only for the game. */
const memoryTop = computed(() => {
  const peak = Math.max(1, ...memory.value.map(({ value }) => value));
  return Math.max(peak, limitMb.value ?? Math.ceil(peak / 1024) * 1024);
});
const time = computed(() => ({
  end: view.now,
  minutes: minutesOf(view.points[0]?.time, view.now, view.minutes),
  step: view.step,
}));
const limitMb = computed(() => open?.limitMb ?? null);
const percent = (value: number) => n(value / 100, "percent");
const processorSummary = computed(
  () =>
    view.cpu && { average: view.cpu.average / 10, highest: view.cpu.highest / 10 },
);
</script>

<template>
  <section class="grid gap-3" :aria-labelledby="`${id}-title`">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h3 :id="`${id}-title`" class="font-medium">{{ t("usage.title") }}</h3>
      <div class="flex gap-1.5" role="group" :aria-label="t('usage.range')">
        <button
          v-for="minutes in RANGES"
          :key="minutes"
          type="button"
          class="chip tabular-nums"
          :aria-pressed="minutes === range"
          @click="range = minutes"
        >
          {{ rangeText(minutes) }}
        </button>
      </div>
    </div>
    <div class="grid gap-3 sm:grid-cols-2">
      <UsageChart
        class="text-chart-processor"
        :title="t('usage.processor')"
        :points="processor"
        :time="time"
        :max="topOf(processor)"
        :current="open && open.cpuPermille !== null ? open.cpuPermille / 10 : null"
        :summary="processorSummary"
        :note="t('usage.wholeComputer')"
        :format="percent"
      />
      <UsageChart
        class="text-chart-memory"
        :title="t('usage.memory')"
        :points="memory"
        :time="time"
        :max="memoryTop"
        :current="open?.memoryMb ?? null"
        :summary="view.memory"
        :note="limitMb ? t('usage.limit', { memory: gigabytes(limitMb) }) : undefined"
        :format="gigabytes"
      />
    </div>
  </section>
</template>
