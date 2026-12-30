<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { ServerState } from "../api";

const { state } = defineProps<{ state: ServerState }>();
const emit = defineEmits<{ dismiss: [] }>();
const { t, d } = useI18n();

const step = computed(() => {
  const { work } = state;
  if (!work) return "";
  const name = t(`work.${work.kind}`);
  return work.stage ? `${name}: ${t(`work.${work.stage}`)} ${work.percent} %` : name;
});
const error = computed(() => state.result?.error ?? null);
</script>

<template>
  <div v-if="state.work" class="grid gap-2 rounded-xl bg-raised p-4">
    <p>{{ step }}</p>
    <progress
      class="h-2 w-full"
      max="100"
      :value="state.work.stage ? state.work.percent : undefined"
      :aria-label="t(`work.${state.work.kind}`)"
    />
  </div>
  <div
    v-else-if="state.result"
    class="flex flex-wrap items-start justify-between gap-3 rounded-xl border p-4"
    :class="error ? 'border-warn text-warn' : 'border-line'"
    :role="error ? 'alert' : 'status'"
  >
    <p class="min-w-0 flex-1 break-words select-text">
      <template v-if="error">
        {{ t(`work.failed.${state.result.kind}`, { time: d(state.result.time * 1000, "long") }) }}
        {{ t(`backups.error.${error.code}`)
        }}<template v-if="error.code !== 'diskFull'">: {{ error.detail }}</template>
      </template>
      <template v-else>{{ t(`work.done.${state.result.kind}`) }}</template>
    </p>
    <button type="button" class="btn text-text" @click="emit('dismiss')">{{ t("work.dismiss") }}</button>
  </div>
</template>
