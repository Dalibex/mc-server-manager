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
</script>

<template>
  <li class="server-card flex items-center gap-4 pr-4">
    <!-- Over the button of the card, to know when the pointer is on the banner -->
    <div
      class="group/banner relative z-10 min-h-20 w-32 shrink-0 self-stretch sm:w-44"
      @click="emit('open')"
    >
      <ServerBanner :server="item.server" class="absolute! inset-0" />
      <BannerButton
        :name="item.server.name"
        class="absolute top-2 left-2"
        @click.stop="emit('changeBanner')"
      />
    </div>
    <ServerIcon :server="item.server" class="size-9" />
    <div class="min-w-0 flex-1 py-3">
      <h3 class="font-semibold">
        <button type="button" class="whole-card" @click="emit('open')">
          <span class="line-clamp-2">{{ item.server.name }}</span>
        </button>
      </h3>
      <p v-if="item.warning" class="text-sm text-warn">{{ item.warning }}</p>
      <p v-if="item.note" class="text-sm wrap-anywhere text-muted">{{ item.note }}</p>
      <p v-if="closed || backup" class="text-sm text-muted">
        {{ [closed, backup].filter(Boolean).join(". ") }}
      </p>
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
