<script setup lang="ts">
import { computed, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { dayOf } from "../day";
import { namesOf, type Action, type HomeServer } from "../home";
import BannerButton from "./BannerButton.vue";
import PlayerFace from "./PlayerFace.vue";
import ServerBanner from "./ServerBanner.vue";
import ServerControls from "./ServerControls.vue";
import ServerIcon from "./ServerIcon.vue";
import ServerStatus from "./ServerStatus.vue";

/** A server that is on, with who is playing. */
const { item, now } = defineProps<{ item: HomeServer; now: number; busy: boolean }>();
const emit = defineEmits<{ open: []; changeBanner: []; act: [action: Action] }>();
const { t, d } = useI18n();
const controls = useTemplateRef("controls");
defineExpose({ focus: () => controls.value?.focus() });

/** More faces do not fit next to each other in a narrow window. */
const MOST_FACES = 5;

const isRunning = computed(() => item.state?.state === "running");
const since = computed(() => {
  const started = item.state?.usage?.started;
  if (!isRunning.value || !started) return null;
  const day = dayOf(started * 1000, now);
  const format = day === "earlier" ? "long" : "hour";
  return t(`home.since.${day}`, { time: d(started * 1000, format) });
});
const players = computed(() => (isRunning.value ? item.state?.players : null));
const names = computed(() => (players.value ? namesOf(item.state) : []));
</script>

<template>
  <li class="server-card @container">
    <!-- In a wide card, the whole banner would be too high above the rest -->
    <div class="flex h-full flex-col @2xl:flex-row">
      <!-- Over the button of the card, to know when the pointer is on the banner -->
      <div
        class="group/banner relative z-10 aspect-[2/1] shrink-0 @2xl:w-[45%] @2xl:max-w-md"
        @click="emit('open')"
      >
        <ServerBanner :server="item.server" class="absolute! inset-0" />
        <BannerButton
          :name="item.server.name"
          class="absolute top-2 left-2"
          @click.stop="emit('changeBanner')"
        />
      </div>
      <div class="flex min-w-0 flex-1 flex-col gap-4 p-4 @2xl:justify-center @2xl:p-6">
        <div class="flex flex-wrap items-center gap-3">
          <ServerIcon :server="item.server" class="size-11" />
          <div class="min-w-32 flex-1">
            <h3 class="text-lg font-semibold">
              <button type="button" class="whole-card" @click="emit('open')">
                <span class="line-clamp-2">{{ item.server.name }}</span>
              </button>
            </h3>
            <p class="text-sm text-muted">
              <ServerStatus class="text-text" :status="item.state" />
              {{ since }}
            </p>
          </div>
          <ServerControls
            v-if="item.state"
            ref="controls"
            class="relative z-10"
            :name="item.server.name"
            :state="item.state"
            :names="names.join(', ')"
            :busy="busy"
            @start="emit('act', 'start')"
            @stop="emit('act', 'stop')"
            @restart="emit('act', 'restart')"
            @kill="emit('act', 'kill')"
          />
        </div>
        <p v-if="item.warning" class="text-sm text-warn">{{ item.warning }}</p>
        <p v-if="item.note" class="text-sm wrap-anywhere text-muted">{{ item.note }}</p>
        <div v-if="players" class="flex min-h-10 flex-wrap items-center gap-x-3 gap-y-2">
          <div v-if="names.length" class="pointer-events-none flex gap-1.5">
            <PlayerFace
              v-for="name in names.slice(0, MOST_FACES)"
              :key="name"
              :name="name"
              :uuid="null"
              is-small
            />
          </div>
          <p class="min-w-32 flex-1 text-sm">
            <span :class="players.online ? 'font-medium' : 'text-muted'">
              {{ players.online ? t("home.playing", players.online) : t("home.noPlayers") }}
            </span>
            <!-- Over the button of the card, so that the pointer can read the ones that do not fit -->
            <span
              v-if="names.length"
              class="relative z-10 line-clamp-1 wrap-anywhere text-muted"
              :title="names.join(', ')"
              @click="emit('open')"
            >
              {{ names.join(", ") }}
            </span>
          </p>
        </div>
      </div>
    </div>
  </li>
</template>
