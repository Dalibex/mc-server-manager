<script setup lang="ts">
import { shallowRef, useTemplateRef, watch, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import { dockerMemory, LEAST_MEMORY, memoryText, parseMemory } from "../memory";

/** A box for an amount such as `6 GB`, which the file has as `6G`. A strange amount that is already
 * in the file does not stop the user from saving the rest. */
const { isChanged } = defineProps<{ isChanged: boolean }>();
const model = defineModel<string>({ required: true });
const { t } = useI18n();
const box = useTemplateRef("box");

/** What the user writes, until they leave the box. */
const text = shallowRef(model.value);
const written = () => dockerMemory(text.value) ?? text.value;
watch(model, (value) => {
  if (value !== written()) text.value = value;
});

watchEffect(
  () => {
    const isWrong = isChanged && dockerMemory(model.value) === null;
    const isLow = (parseMemory(model.value) ?? LEAST_MEMORY) < LEAST_MEMORY;
    const problem = isLow
      ? t("launch.memoryLow", { memory: memoryText(LEAST_MEMORY) })
      : t("launch.memoryUnknown");
    box.value?.setCustomValidity(isWrong ? problem : "");
  },
  { flush: "post" },
);
</script>

<template>
  <input
    ref="box"
    v-model="text"
    type="text"
    autocomplete="off"
    spellcheck="false"
    @input="model = written()"
    @blur="text = model"
  />
</template>
