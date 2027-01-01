<script setup lang="ts">
import { useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { ACCENTS, type Accent } from "../api";

/** The main color of the app. Each one is a small stone in its own colors. */
const { chosen } = defineProps<{ chosen: Accent }>();
const emit = defineEmits<{ choose: [accent: Accent] }>();
const { t } = useI18n();
const id = useId();
const inputs = useTemplateRef("inputs");

function choose(accent: Accent) {
  emit("choose", accent);
  // The browser has already marked it, but it only counts when it is saved
  for (const input of inputs.value ?? []) input.checked = input.value === chosen;
}
</script>

<template>
  <fieldset class="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
    <legend class="sr-only">{{ t("app.accent") }}</legend>
    <span aria-hidden="true" class="text-text">{{ t("app.accent") }}</span>
    <span class="flex flex-wrap gap-1 rounded-xl bg-base p-1">
      <label
        v-for="accent in ACCENTS"
        :key="accent"
        class="grid size-9 cursor-pointer place-items-center rounded-lg border border-transparent transition-colors hover:bg-line has-checked:border-brand has-checked:bg-line has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-brand"
        :title="t(`app.accents.${accent}`)"
      >
        <input
          ref="inputs"
          type="radio"
          class="sr-only"
          :name="id"
          :value="accent"
          :checked="accent === chosen"
          :aria-label="t(`app.accents.${accent}`)"
          @change="choose(accent)"
        />
        <svg viewBox="0 0 20 20" class="stone size-5" :data-accent="accent" aria-hidden="true">
          <path class="top" d="M10 1 18 6 10 11 2 6Z" />
          <path class="left" d="M2 6l8 5v8l-8-5Z" />
          <path class="right" d="M18 6l-8 5v8l8-5Z" />
        </svg>
      </label>
    </span>
  </fieldset>
</template>

<style scoped>
.top {
  fill: color-mix(in oklab, var(--accent), var(--facet) 45%);
}

.left {
  fill: var(--accent);
}

.right {
  fill: color-mix(in oklab, var(--accent), black 30%);
}
</style>
