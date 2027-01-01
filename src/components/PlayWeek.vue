<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { PlayHour } from "../api";
import {
  momentOf,
  stepOf,
  summaryOf,
  topOf,
  weekOf,
  type Cell,
  type WeekHour,
} from "../playHours";

const { hours } = defineProps<{ hours: readonly PlayHour[] }>();
const { t, d, n } = useI18n();
const id = useId();

/** From nobody to the busiest hour. */
const COLORS = ["bg-line", "bg-players-1", "bg-players-2", "bg-players-3", "bg-brand"];
/** Its border has another shape, because a color alone looks like the gray of nobody. */
const NO_DATA = "border border-dashed border-control bg-base";
const DAYS = [
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
  "sunday",
] as const;

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
const hourText = (hour: number) => d(momentOf({ day: 0, hour: hour % 24 }), "hour");

function averageText(average: number) {
  if (average === 0) return t("playWeek.nobody");
  if (average < 0.1) return t("playWeek.few", { average: n(0.1) });
  const rounded = Math.round(average * 10) / 10;
  return t("playWeek.average", { average: n(rounded) }, rounded === 1 ? 1 : 2);
}

function playersText(cell: Cell | null) {
  if (!cell) return t("playWeek.noData");
  const players = averageText(cell.average);
  // One minute with ten players is not an hour with ten players
  const minutes = Math.max(1, Math.round(cell.minutes));
  return minutes < 60 ? t("playWeek.measured", { players }, minutes) : players;
}

const columns = Array.from({ length: 24 }, (_, hour) => hour);
const table = computed(() => {
  const week = weekOf(hours);
  const top = topOf(week);
  const days = week.map((hours, day) => {
    const date = momentOf({ day, hour: 0 });
    const name = capital(d(date, "weekday"));
    const cells = hours.map((cell, hour) => {
      const players = playersText(cell);
      return {
        color: cell ? COLORS[stepOf(cell, top)] : NO_DATA,
        players,
        title: t("playWeek.cell", { day: name, hour: hourText(hour), players }),
      };
    });
    return { name, shortName: capital(d(date, "shortWeekday")), cells };
  });
  return { days, top: averageText(top) };
});

function bestText({ day, hour }: WeekHour) {
  const times = { from: hourText(hour), to: hourText(hour + 1) };
  return t("playWeek.best", { day: t(`playWeek.on.${DAYS[day]}`), ...times });
}

const sentence = computed(() => {
  const summary = summaryOf(hours);
  if (summary.kind === "early") return t("playWeek.early", summary.hours);
  if (summary.kind === "nobody") return t("playWeek.nobodyPlayed");
  const { range } = summary;
  const best = summary.best && bestText(summary.best);
  const usual = range && { from: hourText(range.from), to: hourText(range.to) };
  const texts = [];
  if (usual && best) texts.push(t("playWeek.usualAndBest", { ...usual, best }));
  else if (usual) texts.push(t("playWeek.usual", usual));
  else if (best) texts.push(t("playWeek.onlyBest", { best }));
  else texts.push(t("playWeek.unclear"));
  if (summary.hasGaps) texts.push(t("playWeek.gaps"));
  return texts.join(" ");
});
</script>

<template>
  <section class="grid gap-2" :aria-labelledby="`${id}-title`">
    <h3 :id="`${id}-title`" class="font-medium">{{ t("playWeek.title") }}</h3>
    <p>{{ sentence }}</p>
    <div v-if="hours.length" class="@container grid gap-3 rounded-xl bg-raised p-4">
      <!-- A screen reader goes through the cells of a table without the Tab key -->
      <table class="relative w-full table-fixed border-separate border-spacing-0.5 text-xs">
        <caption class="sr-only">{{ t("playWeek.caption") }}</caption>
        <thead>
          <tr class="text-muted">
            <td class="w-9" />
            <th v-for="hour in columns" :key="hour" scope="col" class="p-0 text-left font-normal">
              <span class="sr-only">{{ hourText(hour) }}</span>
              <span
                v-if="hour % 3 === 0"
                class="w-0 whitespace-nowrap"
                :class="hour % 6 === 0 ? 'block' : 'hidden @md:block'"
                aria-hidden="true"
                >{{ d(momentOf({ day: 0, hour }), "shortHour") }}</span
              >
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="day in table.days" :key="day.name">
            <th scope="row" class="p-0 text-left font-normal text-muted">
              <span class="sr-only">{{ day.name }}</span>
              <span aria-hidden="true">{{ day.shortName }}</span>
            </th>
            <td
              v-for="(cell, hour) in day.cells"
              :key="hour"
              class="h-5 rounded-[3px] p-0 forced-color-adjust-none"
              :class="cell.color"
              :title="cell.title"
            >
              <span class="sr-only">{{ cell.players }}</span>
            </td>
          </tr>
        </tbody>
      </table>
      <div
        class="flex flex-wrap items-center justify-between gap-x-5 gap-y-1 text-xs text-muted"
        aria-hidden="true"
      >
        <p class="flex items-center gap-1.5">
          <span>{{ capital(t("playWeek.nobody")) }}</span>
          <span class="flex gap-0.5">
            <span
              v-for="color in COLORS"
              :key="color"
              class="h-3 w-5 rounded-[3px] forced-color-adjust-none"
              :class="color"
            />
          </span>
          <span class="tabular-nums">{{ table.top }}</span>
        </p>
        <p class="flex items-center gap-1.5">
          <span class="h-3 w-5 rounded-[3px] forced-color-adjust-none" :class="NO_DATA" />
          <span>{{ capital(t("playWeek.noData")) }}</span>
        </p>
      </div>
    </div>
    <p v-if="hours.length" class="text-sm text-muted">{{ t("playWeek.text") }}</p>
  </section>
</template>
