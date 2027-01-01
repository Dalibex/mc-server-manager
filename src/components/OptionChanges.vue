<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { ServerState } from "../api";

/** The changes that a file of a server does not have yet. It goes inside the form that saves them. */
const { state } = defineProps<{
  state: ServerState | undefined;
  count: number;
  canChange: boolean;
  isSaved: boolean;
}>();
const emit = defineEmits<{ discard: [] }>();
const { t } = useI18n();

/** Why the changes have to wait. */
const waitText = computed(() => {
  if (state?.work) return t("game.waitForWork");
  const isClear = state?.state === "stopped" || state?.state === "unknown";
  return isClear ? "" : t("game.stopToSave");
});
</script>

<template>
  <p v-if="!canChange && count" role="status" class="flex flex-wrap items-center gap-3 text-warn">
    {{ t("game.pending", count) }} {{ waitText }}
    <button type="button" class="btn text-sm text-text" @click="emit('discard')">
      {{ t("game.discard") }}
    </button>
  </p>
  <Transition name="rise">
    <div
      v-if="canChange && count"
      class="sticky bottom-0 flex flex-wrap items-center gap-3 rounded-xl border border-line bg-panel p-3 shadow-lg"
    >
      <p class="flex-1 text-sm">{{ t("game.changes", count) }}</p>
      <button type="button" class="btn" @click="emit('discard')">{{ t("game.discard") }}</button>
      <button type="submit" class="btn btn-brand">{{ t("game.save") }}</button>
    </div>
  </Transition>
  <p role="status" class="text-sm text-muted">{{ isSaved ? t("game.saved") : "" }}</p>
</template>
