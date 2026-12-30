<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { Status } from "../api";

const { status } = defineProps<{ status: Status | undefined }>();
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
      class="mr-1.5 inline-block size-2 rounded-full align-middle transition-colors duration-300"
      :class="[colors[state], { breathing: state === 'starting' || state === 'stopping' }]"
      aria-hidden="true"
    />
    {{ t(`state.${state}`) }}
  </span>
</template>
