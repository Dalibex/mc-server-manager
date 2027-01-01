<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { Inside, PlayerNow } from "../playersNow";
import { stayText } from "../usage";
import PlayerFace from "./PlayerFace.vue";

/** Who is inside, and for how long. In a wide window it is as high as the charts next to it, and the
 * players share that height: one is a portrait, and many are a list. */
const { inside, now } = defineProps<{ inside: Inside; now: number }>();
const { t } = useI18n();
const id = useId();

/** More rows can need to move, and the keyboard has to reach them. */
const ROWS = 3;
const hidden = computed(() => Math.max(0, (inside.count ?? 0) - inside.players.length));
const emptyText = computed(() => {
  if (inside.count === null) return t("playing.notTold");
  return inside.count ? t("playing.onlyCount", inside.count) : t("playing.nobody");
});
const countText = computed(() => {
  const { count, max } = inside;
  return count !== null && max ? `${count} / ${max}` : null;
});

function detailOf({ visit }: PlayerNow) {
  if (!visit) return t("players.connected");
  const time = stayText(now - visit.since * 1000, visit.isAtLeast);
  if (visit.isAtLeast) return time ? t("playing.atLeast", { time }) : t("playing.wasInside");
  return time ?? t("playing.justCame");
}
</script>

<template>
  <section
    v-if="!inside.players.length"
    class="flex flex-wrap items-baseline gap-x-3 rounded-xl bg-raised p-4"
    :aria-labelledby="id"
  >
    <h3 :id="id" class="font-medium">{{ t("playing.title") }}</h3>
    <p class="flex-1 text-muted">{{ emptyText }}</p>
    <p v-if="countText" class="text-sm text-muted tabular-nums">{{ countText }}</p>
  </section>
  <section v-else class="flex flex-col gap-3" :aria-labelledby="id">
    <!-- As high as the title of the charts, which has buttons -->
    <div class="flex min-h-7.5 items-center justify-between gap-3">
      <h3 :id="id" class="font-medium">{{ t("playing.title") }}</h3>
      <p v-if="countText" class="text-sm text-muted tabular-nums">{{ countText }}</p>
    </div>
    <div class="flex-1 rounded-xl bg-raised @4xl:relative @4xl:min-h-56">
      <!-- Out of the flow, so that many players do not make it higher than the charts -->
      <div
        class="flex flex-col gap-3 overflow-y-auto rounded-xl p-4 @4xl:absolute @4xl:inset-0"
        role="group"
        :aria-labelledby="id"
        :tabindex="inside.players.length > ROWS ? 0 : undefined"
      >
        <ul class="players flex-1 shrink-0">
          <li v-for="player in inside.players" :key="player.name" class="place appear">
            <div class="player">
              <PlayerFace class="big-face" :name="player.name" :uuid="player.uuid" />
              <div class="min-w-0">
                <p class="name truncate font-medium" :title="player.name">{{ player.name }}</p>
                <p class="time truncate text-muted tabular-nums">{{ detailOf(player) }}</p>
              </div>
            </div>
          </li>
        </ul>
        <p v-if="hidden" class="border-t border-line pt-3 text-sm text-muted">
          {{ t("playing.more", hidden) }}
        </p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.players {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(13rem, 100%), 1fr));
  grid-auto-rows: minmax(2.75rem, 1fr);
  gap: 0.5rem 1rem;
}

/* The size of a player depends on the height that it gets, and not on how many there are */
.place {
  container-type: size;
}

.player {
  display: flex;
  height: 100%;
  align-items: center;
  gap: 0.75rem;
}

/* Two classes, because the face has its own size */
.player .big-face {
  --face: clamp(2rem, 52cqh, 6.5rem);
}

.name {
  font-size: 0.875rem;
  line-height: 1.25rem;
}

.time {
  font-size: 0.75rem;
  line-height: 1rem;
}

@container (min-height: 4rem) {
  .name {
    font-size: 1rem;
    line-height: 1.5rem;
  }

  .time {
    font-size: 0.875rem;
    line-height: 1.25rem;
  }
}

@container (min-height: 10rem) {
  .player {
    flex-direction: column;
    justify-content: center;
    text-align: center;
  }

  .name {
    font-size: 1.125rem;
    line-height: 1.75rem;
  }
}
</style>
