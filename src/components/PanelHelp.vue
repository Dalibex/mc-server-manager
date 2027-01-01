<script setup lang="ts">
import { useI18n } from "vue-i18n";

const { t } = useI18n();
</script>

<!-- How to order the panel without this menu. A screen reader has it in `aria-keyshortcuts`. -->
<template>
  <p class="mt-1 border-t border-line px-3 pt-2 pb-1.5 text-xs text-muted" aria-hidden="true">
    {{ t("groups.help") }}
  </p>
</template>
