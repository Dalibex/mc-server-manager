<script setup lang="ts">
/** The steps of an explanation, next to each other when there is room. */
const { steps } = defineProps<{ steps: readonly string[] }>();
</script>

<template>
  <ol
    class="grid gap-3"
    :class="steps.length === 3 ? '@2xl:grid-cols-3' : '@xl:grid-cols-2 @5xl:grid-cols-4'"
    role="list"
  >
    <li v-for="(step, index) in steps" :key="index" class="flex gap-3 rounded-lg border border-line p-3">
      <span
        class="grid size-6 shrink-0 place-items-center rounded-full bg-line text-sm font-medium"
        aria-hidden="true"
      >
        {{ index + 1 }}
      </span>
      <p class="min-w-0 flex-1 wrap-anywhere select-text">{{ step }}</p>
    </li>
  </ol>
</template>
