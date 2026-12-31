<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { Status } from "../api";

const { status, isDot } = defineProps<{
  status: Status | undefined;
  /** Without the name of the state, when it is in another place. */
  isDot?: boolean;
}>();
const { t } = useI18n();

const colors = {
  checking: "bg-line",
  running: "bg-brand",
  starting: "bg-warn",
  stopping: "bg-warn",
  stopped: "bg-danger",
  unknown: "bg-muted",
};
const state = computed(() => status?.state ?? "checking");
</script>

<template>
  <span class="whitespace-nowrap">
    <span
      class="inline-block rounded-full align-middle transition-colors duration-300"
      :class="[
        colors[state],
        isDot ? 'size-3 border-2 border-panel' : 'mr-1.5 size-2',
        { breathing: state === 'starting' || state === 'stopping' },
      ]"
      aria-hidden="true"
    />
    <template v-if="!isDot">{{ t(`state.${state}`) }}</template>
  </span>
</template>
