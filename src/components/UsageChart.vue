<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { minutesOf, piecesOf, place, type ChartPoint, type Scale } from "../usage";

const { title, points, max, format } = defineProps<{
  title: string;
  points: readonly ChartPoint[];
  /** The value at the top. */
  max: number;
  /** What the top means, if it is a limit and not only the end of the scale. */
  note?: string;
  format: (value: number) => string;
}>();
const { t, d } = useI18n();

const last = computed(() => points[points.length - 1]);
const scale = computed<Scale>(() => ({
  end: last.value?.time ?? 0,
  minutes: minutesOf(points),
  max,
}));
const lines = computed(() =>
  piecesOf(points).map((piece) => {
    const spots = piece.map((point) => place(point, scale.value));
    const line = spots.map(({ x, y }) => `${x.toFixed(2)} ${y.toFixed(2)}`).join("L");
    const [first] = spots;
    const { x } = spots[spots.length - 1];
    return { line: `M${line}`, area: `M${first.x} 100L${line}L${x} 100Z` };
  }),
);

const summary = computed(() => {
  if (!last.value) return t("usage.measuring");
  const values = points.map(({ value }) => value);
  return t("usage.summary", {
    title,
    minutes: scale.value.minutes,
    now: format(last.value.value),
    average: format(values.reduce((sum, value) => sum + value, 0) / values.length),
    highest: format(Math.max(...values)),
  });
});

/** The sample under the pointer. */
const pointed = shallowRef<ChartPoint | null>(null);
const spotOf = (point: ChartPoint | null | undefined) => (point ? place(point, scale.value) : null);
const pointedSpot = computed(() => spotOf(pointed.value));
const lastSpot = computed(() => spotOf(last.value));

function follow(event: PointerEvent) {
  const box = event.currentTarget;
  if (!(box instanceof HTMLElement) || !last.value) return;
  const { left, width } = box.getBoundingClientRect();
  const wanted = ((event.clientX - left) / width) * 100;
  const distance = (point: ChartPoint) => Math.abs(place(point, scale.value).x - wanted);
  pointed.value = points.reduce((best, point) => (distance(point) < distance(best) ? point : best));
}
</script>

<template>
  <figure class="grid gap-3 rounded-xl bg-raised p-4">
    <figcaption class="flex flex-wrap items-baseline justify-between gap-x-3">
      <span class="text-sm text-muted">{{ title }}</span>
      <span class="text-lg font-medium text-text tabular-nums">{{ last ? format(last.value) : "–" }}</span>
    </figcaption>
    <div class="relative h-28" @pointermove="follow" @pointerleave="pointed = null">
      <svg
        viewBox="0 0 100 100"
        preserveAspectRatio="none"
        role="img"
        :aria-label="summary"
        class="size-full overflow-visible"
      >
        <path
          v-for="y in [0, 50, 100]"
          :key="y"
          :d="`M0 ${y}H100`"
          class="stroke-line"
          vector-effect="non-scaling-stroke"
        />
        <g v-for="({ line, area }, index) in lines" :key="index">
          <path :d="area" fill="currentColor" opacity="0.18" />
          <path
            :d="line"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linejoin="round"
            stroke-linecap="round"
            vector-effect="non-scaling-stroke"
          />
        </g>
      </svg>
      <p v-if="points.length < 2" class="absolute inset-0 grid place-items-center text-sm text-muted">
        {{ t("usage.measuring") }}
      </p>
      <template v-else>
        <span class="absolute top-1 left-1 text-xs text-muted" aria-hidden="true">
          {{ format(max) }}
        </span>
        <!-- With a new key, the ring moves once for each measure, and rests in between -->
        <span
          v-if="last && lastSpot"
          :key="last.time"
          class="live-dot absolute size-2 -translate-1/2 rounded-full bg-current"
          :style="{ left: `${lastSpot.x}%`, top: `${lastSpot.y}%` }"
          aria-hidden="true"
        />
        <div v-if="pointed && pointedSpot" class="pointer-events-none absolute inset-0" aria-hidden="true">
          <span
            class="absolute inset-y-0 w-px bg-control"
            :style="{ left: `${pointedSpot.x}%` }"
          />
          <span
            class="absolute size-2.5 -translate-1/2 rounded-full border-2 border-raised bg-current"
            :style="{ left: `${pointedSpot.x}%`, top: `${pointedSpot.y}%` }"
          />
          <p
            class="absolute top-0 rounded-lg border border-line bg-panel px-2 py-1 text-xs whitespace-nowrap text-text"
            :class="pointedSpot.x > 50 ? '-translate-x-[calc(100%+0.5rem)]' : 'translate-x-2'"
            :style="{ left: `${pointedSpot.x}%` }"
          >
            <span class="font-medium tabular-nums">{{ format(pointed.value) }}</span>
            <span class="ml-2 text-muted tabular-nums">{{ d(pointed.time, "time") }}</span>
          </p>
        </div>
      </template>
    </div>
    <p class="flex justify-between gap-3 text-xs text-muted">
      <span>{{ t("usage.minutesAgo", { minutes: scale.minutes }) }}</span>
      <span v-if="note">{{ note }}</span>
      <span>{{ t("usage.now") }}</span>
    </p>
  </figure>
</template>
