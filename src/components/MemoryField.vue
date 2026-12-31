<script setup lang="ts">
import { computed, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { useGigabytes } from "../gigabytes";
import { memoryText, parseMemory } from "../memory";

/** Three ways to choose the same amount: write it, move the bar, or press a usual one. */
const { mb, min, max, step, save } = defineProps<{
  mb: number;
  min: number;
  max: number;
  step: number;
  /** Where the current amount comes from. */
  source: string;
  /** Returns whether it went well. */
  save: (mb: number) => Promise<boolean>;
}>();
const { t } = useI18n();
const gigabytes = useGigabytes();
/** Down to a tenth of a gigabyte. The user could not choose the amount that it shows otherwise. */
const most = computed(() => gigabytes(Math.floor(max / 102.4) * 102.4));
const id = useId();

const USUAL_GB = [2, 4, 6, 8, 10, 12, 16, 24, 32];
const usual = computed(() =>
  USUAL_GB.map((gb) => gb * 1024).filter((amount) => amount >= min && amount <= max),
);

const text = shallowRef("");
/** The value of the bar while the user moves it. */
const moving = shallowRef<number | null>(null);
const problem = shallowRef<string | null>(null);

/** What the user is writing must not change because an earlier save ends. */
let isWriting = false;

function reset() {
  isWriting = false;
  moving.value = null;
  problem.value = null;
  text.value = memoryText(mb);
}

/** The amount that the app is saving, unless the user has started to choose another one. */
let sent: number | null = null;
watch(
  () => mb,
  () => {
    // A newer choice is on its way
    if (!isWriting && (sent === null || sent === mb)) reset();
  },
  { immediate: true },
);

async function choose(amount: number) {
  if (amount === sent) return;
  if (amount === mb && sent === null) return reset();
  sent = amount;
  const isSaved = await save(amount);
  if (sent !== amount) return;
  sent = null;
  if (!isSaved && !isWriting) reset();
}

function startWriting() {
  isWriting = true;
  sent = null;
}

function write() {
  isWriting = false;
  const amount = parseMemory(text.value);
  if (amount === null) problem.value = t("launch.memoryUnknown");
  else if (amount < min) problem.value = t("launch.memoryLow", { memory: gigabytes(min) });
  else if (amount > max) problem.value = t("launch.memoryHigh", { memory: most.value });
  else choose(amount);
}

function move(event: Event, isEnd: boolean) {
  if (!(event.target instanceof HTMLInputElement)) return;
  const amount = Number(event.target.value);
  isWriting = false;
  if (!isEnd) sent = null;
  moving.value = amount;
  problem.value = null;
  text.value = memoryText(amount);
  if (isEnd) choose(amount);
}
</script>

<template>
  <div class="grid gap-3" role="group" :aria-labelledby="`${id}-label`">
    <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
      <label :id="`${id}-label`" :for="`${id}-text`" class="text-sm text-muted">
        {{ t("launch.memory") }}
      </label>
      <div class="flex items-center gap-2">
        <span class="text-sm text-muted">{{ moving === null ? source : "" }}</span>
        <input
          :id="`${id}-text`"
          v-model="text"
          type="text"
          class="field w-32 text-right font-medium tabular-nums"
          autocomplete="off"
          spellcheck="false"
          :aria-invalid="problem !== null"
          :aria-describedby="`${id}-help`"
          @input="startWriting"
          @change="write"
          @keydown.enter.prevent="write"
          @keydown.esc="reset"
        />
      </div>
    </div>
    <input
      type="range"
      :aria-label="t('launch.memory')"
      :min="min"
      :max="max"
      :step="step"
      :value="moving ?? mb"
      :aria-valuetext="memoryText(moving ?? mb)"
      @input="move($event, false)"
      @change="move($event, true)"
    />
    <div class="flex flex-wrap gap-1.5">
      <button
        v-for="amount in usual"
        :key="amount"
        type="button"
        class="chip"
        :aria-pressed="amount === (moving ?? mb)"
        @click="choose(amount)"
      >
        {{ memoryText(amount) }}
      </button>
    </div>
    <p :id="`${id}-help`" class="text-sm" :class="problem ? 'text-warn' : 'text-muted'">
      <span v-if="problem" role="alert">{{ problem }}</span>
      <template v-else>
        {{ t("launch.memoryHelp", { min: gigabytes(min), max: most }) }}
      </template>
    </p>
  </div>
</template>
