<script setup lang="ts">
import { computed, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { PlayerTime } from "../api";
import { dayOf, isThisWeek } from "../day";
import { playedText } from "../playHours";
import type { OnlinePlayer } from "../players";
import PlayerFace from "./PlayerFace.vue";

const { times, online } = defineProps<{
  /** With the longest one first. */
  times: readonly PlayerTime[];
  online: readonly OnlinePlayer[];
}>();
const { t, d, n } = useI18n();
const id = useId();

/** The rows that the list adds each time, because each one asks for a skin. */
const PAGE = 30;
const limit = shallowRef(10);
const rest = computed(() => Math.max(0, times.length - limit.value));

/** The date is the one of the last save of the player, so it says when they were here, and not when
 * they came in. */
function seenText(lastSeen: number | null) {
  if (lastSeen === null) return null;
  const time = lastSeen * 1000;
  const now = Date.now();
  const date = d(time, isThisWeek(time, now) ? "weekday" : "day");
  return t(`playerTimes.seen.${dayOf(time, now)}`, { date });
}

const rows = computed(() => {
  const connected = new Set(online.map(({ name }) => name.toLowerCase()));
  const longest = Math.max(1, times[0]?.played ?? 0);
  return times.slice(0, limit.value).map((time) => {
    const isOnline = time.name !== null && connected.has(time.name.toLowerCase());
    return {
      uuid: time.uuid,
      // Without a name, the app does not look for the skin
      faceName: time.name ?? "",
      name: time.name ?? t("playerTimes.unknown"),
      isOnline,
      detail: isOnline ? t("playerTimes.now") : seenText(time.lastSeen),
      played: playedText(time.played, (hours) => n(hours)),
      share: (time.played / longest) * 100,
    };
  });
});
</script>

<template>
  <section class="grid gap-2" :aria-labelledby="`${id}-title`">
    <h3 :id="`${id}-title`" class="font-medium">{{ t("playerTimes.title") }}</h3>
    <p v-if="!rows.length" class="text-sm text-muted">{{ t("playerTimes.nobody") }}</p>
    <template v-else>
      <ul class="grid gap-3 rounded-xl bg-raised p-4">
        <li v-for="row in rows" :key="row.uuid" class="flex items-center gap-3">
          <PlayerFace :name="row.faceName" :uuid="row.uuid" is-small />
          <div class="grid min-w-0 flex-1 gap-1">
            <p class="flex items-baseline gap-2">
              <span class="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2">
                <span class="font-medium wrap-anywhere">{{ row.name }}</span>
                <span
                  v-if="row.detail"
                  class="text-sm"
                  :class="row.isOnline ? 'text-brand' : 'text-muted'"
                  >{{ row.detail }}</span
                >
              </span>
              <span class="whitespace-nowrap tabular-nums">{{ row.played }}</span>
            </p>
            <span class="block h-1.5 overflow-hidden rounded-full bg-line" aria-hidden="true">
              <span
                class="block h-full min-w-1 rounded-full bg-brand"
                :style="{ width: `${row.share}%` }"
              />
            </span>
          </div>
        </li>
      </ul>
      <button
        v-if="rest"
        type="button"
        class="btn justify-self-start text-sm"
        @click="limit += PAGE"
      >
        {{ t("players.more", { count: Math.min(PAGE, rest) }) }}
      </button>
      <p class="text-sm text-muted">{{ t("playerTimes.text") }}</p>
    </template>
  </section>
</template>
