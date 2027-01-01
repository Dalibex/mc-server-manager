<script setup lang="ts">
import { computed, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed } from "../api";
import { dayOf } from "../day";
import type { Action, HomeServer } from "../home";
import type { LastTimes } from "../useLastTimes";
import BannerButton from "./BannerButton.vue";
import ServerBanner from "./ServerBanner.vue";
import ServerControls from "./ServerControls.vue";
import ServerIcon from "./ServerIcon.vue";
import ServerStatus from "./ServerStatus.vue";

/** A server that is off, with what the user may want to know before they start it. */
const { item, times, now } = defineProps<{
  item: HomeServer;
  times: LastTimes | undefined;
  now: number;
  busy: boolean;
}>();
const emit = defineEmits<{ open: []; changeBanner: []; act: [action: Action] }>();
const { t, d } = useI18n();
const controls = useTemplateRef("controls");
defineExpose({ focus: () => controls.value?.focus() });

const closed = computed(() => {
  if (!times?.closed) return null;
  const day = dayOf(times.closed, now);
  return t(`home.closed.${day}`, { time: d(times.closed, day === "earlier" ? "long" : "hour") });
});
const backup = computed(() => {
  if (!times?.backup) return null;
  if (times.backup === "none") return t("home.backup.none");
  return t(`home.backup.${dayOf(times.backup, now)}`, { date: d(times.backup, "day") });
});
const lastTimes = computed(() => [closed.value, backup.value].filter(Boolean).join(". "));
/** A long text does not fit in its line. The button covers the card, so its title has all of them. */
const title = computed(() =>
  [item.server.name, item.warning, item.note, lastTimes.value].filter(Boolean).join("\n"),
);
</script>

<template>
  <li class="server-card flex h-28 items-center gap-4 pr-4">
    <!-- Over the button of the card, to know when the pointer is on the banner -->
    <div
      class="group/banner relative z-10 w-36 shrink-0 self-stretch @2xl:w-52"
      @click="emit('open')"
    >
      <ServerBanner :server="item.server" class="absolute! inset-0" />
      <BannerButton
        :name="item.server.name"
        class="absolute top-2 left-2"
        @click.stop="emit('changeBanner')"
      />
    </div>
    <ServerIcon :server="item.server" class="size-12" />
    <!-- One line for each text, so that every row has the same height -->
    <div class="min-w-0 flex-1">
      <h3 class="text-lg font-semibold">
        <button
          type="button"
          class="whole-card block max-w-full truncate"
          :title="title"
          @click="emit('open')"
        >
          {{ item.server.name }}
        </button>
      </h3>
      <p v-if="item.warning" class="truncate text-sm text-warn">{{ item.warning }}</p>
      <p v-if="item.note" class="truncate text-sm text-muted">{{ item.note }}</p>
      <p v-if="lastTimes" class="truncate text-sm text-muted">{{ lastTimes }}</p>
      <p v-else-if="!item.state || !looksClosed(item.state)" class="text-sm">
        <ServerStatus :status="item.state" />
      </p>
    </div>
    <ServerControls
      v-if="item.state"
      ref="controls"
      class="relative z-10"
      :name="item.server.name"
      :state="item.state"
      names=""
      :busy="busy"
      @start="emit('act', 'start')"
      @stop="emit('act', 'stop')"
      @restart="emit('act', 'restart')"
      @kill="emit('act', 'kill')"
    />
  </li>
</template>
