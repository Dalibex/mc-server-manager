<script setup lang="ts">
/** A button at the end of the side panel. Its icon is in line with the ones of the servers, and it
 * is what stays when the panel is collapsed. */
const { text, isCollapsed, note } = defineProps<{
  text: string;
  isCollapsed: boolean;
  /** Something more to say about it, such as why it is off. */
  note?: string;
}>();
defineSlots<{ default(): unknown }>();
</script>

<template>
  <button
    type="button"
    class="flex w-full items-center gap-3 text-left"
    :class="isCollapsed ? 'justify-center px-0' : 'px-3'"
    :title="isCollapsed ? [text, note].filter(Boolean).join('. ') : undefined"
  >
    <span class="grid h-6 w-8 shrink-0 place-items-center" aria-hidden="true">
      <svg viewBox="0 0 16 16" class="size-4"><slot /></svg>
    </span>
    <span class="min-w-0 truncate" :class="{ 'sr-only': isCollapsed }">{{ text }}</span>
  </button>
</template>
