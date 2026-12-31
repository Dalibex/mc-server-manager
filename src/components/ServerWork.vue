<script setup lang="ts">
import { computed, onScopeDispose, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import type { ServerState } from "../api";
import { useWorkErrorText } from "../errors";

const { state } = defineProps<{ state: ServerState }>();
const emit = defineEmits<{ dismiss: [] }>();
const { t, d } = useI18n();
const workErrorText = useWorkErrorText();

/** How long the bar stays full before the result takes its place. */
const FULL_MS = 700;
/** A work that has just ended well, so that the bar reaches its end. */
const ended = shallowRef<ServerState["work"]>(null);
let timer: ReturnType<typeof setTimeout> | undefined;
watch(
  () => state.work,
  (work, before) => {
    clearTimeout(timer);
    ended.value = null;
    if (work || !before || !state.result || state.result.error) return;
    ended.value = { ...before, stage: "checking", percent: 100 };
    timer = setTimeout(() => (ended.value = null), FULL_MS);
  },
);
onScopeDispose(() => clearTimeout(timer));

const work = computed(() => state.work ?? ended.value);
const step = computed(() => {
  if (!work.value) return "";
  const { kind, stage } = work.value;
  return stage ? `${t(`work.${kind}`)}: ${t(`work.${stage}`)}` : t(`work.${kind}`);
});
const error = computed(() => state.result?.error ?? null);
const needsDockerClosed = computed(
  () =>
    state.work?.kind === "backup" &&
    state.state === "stopped" &&
    state.reason?.code === "dockerStopped",
);
</script>

<template>
  <div v-if="work" class="grid gap-3 rounded-xl bg-raised p-4">
    <p class="flex flex-wrap items-baseline justify-between gap-x-3">
      <span>{{ step }}</span>
      <span v-if="work.stage" class="font-medium tabular-nums">{{ work.percent }} %</span>
    </p>
    <div
      class="work-track"
      role="progressbar"
      :aria-label="t(`work.${work.kind}`)"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-valuenow="work.stage ? work.percent : undefined"
    >
      <div
        v-if="work.stage"
        class="work-bar"
        :class="{ 'is-ending': ended }"
        :style="{ transform: `translateX(${work.percent - 100}%)` }"
      />
      <div v-else class="work-wait" />
    </div>
    <p v-if="needsDockerClosed" class="text-sm text-warn">{{ t("backups.keepDockerClosed") }}</p>
  </div>
  <div
    v-else-if="state.result"
    class="appear flex flex-wrap items-start justify-between gap-3 rounded-xl border p-4"
    :class="error ? 'border-warn text-warn' : 'border-line'"
    :role="error ? 'alert' : 'status'"
  >
    <p class="min-w-0 flex-1 break-words select-text">
      <template v-if="error">
        <!-- The backup can be good even if the server does not save since then -->
        <template v-if="error.code !== 'savingIsOff'">
          {{ t(`work.failed.${state.result.kind}`, { time: d(state.result.time * 1000, "long") }) }}
        </template>
        {{ workErrorText(error) }}
      </template>
      <template v-else>{{ t(`work.done.${state.result.kind}`) }}</template>
    </p>
    <button type="button" class="btn text-text" @click="emit('dismiss')">{{ t("work.dismiss") }}</button>
  </div>
</template>

<style scoped>
.work-track {
  height: 0.5rem;
  overflow: hidden;
  border-radius: 999px;
  background: var(--color-line);
}

/* The app looks every two seconds, and the bar needs a bit more to reach each new value. So it moves
   all the time and never waits. */
.work-bar {
  position: relative;
  height: 100%;
  overflow: hidden;
  border-radius: inherit;
  background: var(--color-brand);
  transition: transform 2300ms linear;
}

.work-bar.is-ending {
  transition: transform 450ms var(--ease-out);
}

/* A light that crosses the bar, for a large world that moves slowly */
.work-bar::after {
  position: absolute;
  inset: 0;
  background: linear-gradient(90deg, transparent 30%, rgb(255 255 255 / 0.35) 50%, transparent 70%);
  content: "";
  animation: shine 1.8s linear infinite;
}

.work-wait {
  width: 30%;
  height: 100%;
  border-radius: inherit;
  background: var(--color-brand);
  animation: slide 1.4s linear infinite;
}

@keyframes shine {
  from {
    transform: translateX(-100%);
  }
  to {
    transform: translateX(100%);
  }
}

@media (prefers-reduced-motion: reduce) {
  .work-bar::after,
  .work-wait {
    animation: none;
  }
}
</style>
