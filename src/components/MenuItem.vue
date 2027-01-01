<script setup lang="ts">
/** An option of a `MenuButton`. */
const { isChosen = undefined } = defineProps<{
  /** Only for the options that choose one thing between several. */
  isChosen?: boolean;
}>();
defineSlots<{ default(): unknown }>();
</script>

<template>
  <button
    type="button"
    :role="isChosen === undefined ? 'menuitem' : 'menuitemradio'"
    :aria-checked="isChosen"
    tabindex="-1"
    class="flex min-h-9 w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left transition-colors hover:bg-line focus-visible:-outline-offset-2"
  >
    <span class="min-w-0 flex-1 wrap-anywhere"><slot /></span>
    <svg v-if="isChosen" viewBox="0 0 16 16" class="size-4 shrink-0 text-brand" aria-hidden="true">
      <path
        d="M3 8.500 6.500 12 13 4.500"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  </button>
</template>
