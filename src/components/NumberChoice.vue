<script setup lang="ts">
import { computed, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { parseWhole } from "../wholeNumber";

/** A list with the usual numbers, next to a field for any other one. They always say the same. */
const { value, usual, min, max } = defineProps<{
  /** Zero is an option of the list, such as "Off", and leaves the field empty. */
  value: number;
  usual: readonly { value: number; text: string }[];
  min: number;
  max: number;
  label: string;
  /** What the list says for a number that is not usual. */
  custom: string;
  /** What the number counts. */
  unit: string;
}>();
const emit = defineEmits<{ change: [value: number] }>();
const { t } = useI18n();
const id = useId();

const CUSTOM = "custom";
const field = useTemplateRef("field");
const text = shallowRef("");
const isWrong = shallowRef(false);
/** The user has chosen the last option of the list, and has not written yet. */
const isCustom = shallowRef(false);
const textOf = (number: number) => (number ? String(number) : "");
/** It follows what the user writes, also before the app saves it. */
const listed = computed(() => {
  const same = usual.find((one) => textOf(one.value) === text.value.trim());
  const isCleared = same?.value === 0 && value !== 0;
  return isCustom.value || isCleared ? CUSTOM : (same?.value ?? CUSTOM);
});

function reset() {
  isCustom.value = false;
  isWrong.value = false;
  text.value = textOf(value);
}
watch(() => value, reset, { immediate: true });

function choose(event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return;
  if (event.target.value === CUSTOM) {
    isCustom.value = true;
    field.value?.select();
    return;
  }
  const chosen = Number(event.target.value);
  reset();
  if (chosen !== value) emit("change", chosen);
}

function write() {
  const number = parseWhole(text.value, min, max);
  isWrong.value = number === null;
  if (number === value) reset();
  else if (number !== null) emit("change", number);
}
</script>

<template>
  <div class="grid content-start gap-1">
    <label :for="`${id}-list`" class="text-sm text-muted">{{ label }}</label>
    <select :id="`${id}-list`" class="field" :value="listed" @change="choose">
      <option v-for="one in usual" :key="one.value" :value="one.value">{{ one.text }}</option>
      <option :value="CUSTOM">{{ custom }}</option>
    </select>
    <div class="flex items-center gap-2">
      <input
        ref="field"
        v-model="text"
        type="text"
        inputmode="numeric"
        class="field w-24 text-right tabular-nums"
        autocomplete="off"
        :aria-label="`${label}: ${unit}`"
        :aria-invalid="isWrong"
        :aria-describedby="`${id}-help`"
        @input="isCustom = false"
        @change="write"
        @keydown.enter.prevent="write"
        @keydown.esc="reset"
      />
      <span class="text-sm" aria-hidden="true">{{ unit }}</span>
    </div>
    <p :id="`${id}-help`" class="text-sm" :class="isWrong ? 'text-warn' : 'text-muted'">
      <span :role="isWrong ? 'alert' : undefined">{{ t("numberBetween", { min, max }) }}</span>
    </p>
  </div>
</template>
