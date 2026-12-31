<script setup lang="ts">
import { useI18n } from "vue-i18n";

/** It is over the banner, so its colors do not follow the theme. It appears when the pointer is
 * on the banner, whose element needs the class `group/banner`, or when it has the focus. */
const { name } = defineProps<{ name: string }>();
const { t } = useI18n();
</script>

<template>
  <button
    type="button"
    class="grid size-9 place-items-center rounded-full bg-black/65 text-white opacity-0 transition-opacity group-hover/banner:opacity-100 focus-visible:opacity-100 hover:bg-black/85 focus-visible:-outline-offset-3! focus-visible:outline-white!"
    :aria-label="t('banner.changeOf', { name })"
    :title="t('banner.change')"
  >
    <svg viewBox="0 0 16 16" class="size-4" aria-hidden="true">
      <path
        d="M2.500 13.500 3.200 10.500 10.800 2.900 13.100 5.200 5.500 12.800Z"
        fill="none"
        stroke="currentColor"
        stroke-width="1.500"
        stroke-linejoin="round"
      />
    </svg>
  </button>
</template>
