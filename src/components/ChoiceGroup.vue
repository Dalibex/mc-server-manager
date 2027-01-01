<script setup lang="ts" generic="Value extends string">
import { useId, useTemplateRef } from "vue";

/** A few options, of which one is on. The parent can refuse a change, such as when the app cannot
 * save it. */
const { chosen } = defineProps<{
  label: string;
  options: readonly { value: Value; text: string }[];
  chosen: Value;
}>();
const emit = defineEmits<{ choose: [value: Value] }>();
const id = useId();
const inputs = useTemplateRef("inputs");

function choose(value: Value) {
  emit("choose", value);
  // The browser has already marked it, but it only counts when the parent says so
  for (const input of inputs.value ?? []) input.checked = input.value === chosen;
}
</script>

<template>
  <fieldset class="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
    <legend class="sr-only">{{ label }}</legend>
    <span aria-hidden="true" class="text-text">{{ label }}</span>
    <span class="flex flex-wrap gap-1 rounded-xl bg-base p-1">
      <label
        v-for="{ value, text } in options"
        :key="value"
        class="cursor-pointer rounded-lg border border-transparent px-3 py-1.5 text-sm text-muted transition-colors hover:border-brand/45 hover:text-text has-checked:border-brand has-checked:bg-line has-checked:text-text has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-brand"
      >
        <input
          ref="inputs"
          type="radio"
          class="sr-only"
          :name="id"
          :value="value"
          :checked="value === chosen"
          @change="choose(value)"
        />
        {{ text }}
      </label>
    </span>
  </fieldset>
</template>
