<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { DANGER_TEXTS, type Danger } from "../useInvite";

/** What to know before anybody can reach the server, with the way to change it. */
const { dangers } = defineProps<{ dangers: readonly Danger[] }>();
const emit = defineEmits<{ go: [tab: "access" | "settings"] }>();
const { t } = useI18n();

/** The tab that changes it. The app cannot change what it cannot read. */
const tab = computed(() => {
  if (dangers.includes("noWhitelist")) return "access";
  return dangers.includes("falseNames") ? "settings" : null;
});
</script>

<template>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="min-w-0 flex-1 basis-72 text-sm text-warn">
      <p v-for="danger in dangers" :key="danger">{{ t(DANGER_TEXTS[danger]) }}</p>
    </div>
    <button v-if="tab" type="button" class="btn" @click="emit('go', tab)">
      {{ t(`invite.access.${tab}`) }}
    </button>
  </div>
</template>
