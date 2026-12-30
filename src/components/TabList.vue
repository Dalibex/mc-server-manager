<script setup lang="ts" generic="Name extends string">
import { useTemplateRef } from "vue";

const { names, id } = defineProps<{
  names: readonly Name[];
  texts: Record<Name, string>;
  label: string;
  /** The panel of a tab has the id `<id>-panel`, and the tab has `<id>-<name>`. */
  id: string;
}>();
const selected = defineModel<Name>({ required: true });
const buttons = useTemplateRef("buttons");

function move(step: number) {
  const index = (names.indexOf(selected.value) + step + names.length) % names.length;
  selected.value = names[index];
  buttons.value?.[index]?.focus();
}
</script>

<template>
  <div role="tablist" :aria-label="label" class="flex flex-wrap gap-1 border-b border-line">
    <button
      v-for="name in names"
      :id="`${id}-${name}`"
      :key="name"
      ref="buttons"
      type="button"
      role="tab"
      :aria-selected="name === selected"
      :aria-controls="`${id}-panel`"
      :tabindex="name === selected ? 0 : -1"
      class="-mb-px border-b-2 px-3 py-2 font-medium hover:text-text"
      :class="name === selected ? 'border-brand text-text' : 'border-transparent text-muted'"
      @click="selected = name"
      @keydown.right.prevent="move(1)"
      @keydown.left.prevent="move(-1)"
    >
      {{ texts[name] }}
    </button>
  </div>
</template>
