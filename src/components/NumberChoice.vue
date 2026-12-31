<script setup lang="ts">
import { useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { CUSTOM, useNumberChoice } from "../useNumberChoice";

/** A list with the usual numbers, over a field for any other one. */
const { value, usual, min, max, save } = defineProps<{
  value: number;
  usual: readonly { value: number; text: string }[];
  min: number;
  max: number;
  label: string;
  /** What the list says for a number that is not usual. */
  custom: string;
  /** What the number counts. */
  unit: string;
  save: (number: number) => Promise<boolean>;
}>();
const { t } = useI18n();
const id = useId();
const field = useTemplateRef("field");

const { text, listed, isWrong, isFocused, reset, choose, typed, finish } = useNumberChoice({
  value: () => value,
  usual: () => usual.map((one) => one.value),
  limits: () => ({ min, max }),
  save: (number) => save(number),
});

function pick(event: Event) {
  if (!(event.target instanceof HTMLSelectElement)) return;
  const option = event.target.value;
  choose(option === CUSTOM ? CUSTOM : Number(option));
  if (option === CUSTOM) field.value?.select();
}
</script>

<template>
  <div class="grid content-start gap-1">
    <label :for="`${id}-list`" class="text-sm text-muted">{{ label }}</label>
    <select :id="`${id}-list`" class="field" :value="listed" @change="pick">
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
        @focus="isFocused = true"
        @blur="isFocused = false"
        @input="typed"
        @change="finish"
        @keydown.enter.prevent="finish"
        @keydown.esc="reset"
      />
      <span class="text-sm" aria-hidden="true">{{ unit }}</span>
    </div>
    <div :id="`${id}-help`" class="text-sm">
      <!-- A new element, so that a screen reader says it -->
      <p v-if="isWrong" role="alert" class="text-warn">{{ t("numberBetween", { min, max }) }}</p>
      <p v-else class="text-muted">{{ t("numberBetween", { min, max }) }}</p>
    </div>
  </div>
</template>
