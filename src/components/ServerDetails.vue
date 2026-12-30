<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { Server } from "../api";

const { server } = defineProps<{ server: Server }>();
const { t } = useI18n();

const facts = computed(() => [
  { label: t("type"), value: t(`loader.${server.loader}`) },
  { label: t("version"), value: server.minecraftVersion ?? t("unknown") },
  { label: t("port"), value: String(server.port) },
]);
</script>

<template>
  <article class="grid gap-5">
    <header>
      <h2 class="text-2xl font-semibold break-words">{{ server.name }}</h2>
      <p class="text-muted">{{ t(`runtime.${server.runtime}`) }}</p>
    </header>
    <p v-if="server.problem" class="rounded-xl border border-warn p-4 text-warn">
      {{ t("problem") }}: {{ server.problem }}
    </p>
    <dl class="grid gap-3 sm:grid-cols-3">
      <div v-for="fact in facts" :key="fact.label" class="rounded-xl bg-raised p-4">
        <dt class="text-sm text-muted">{{ fact.label }}</dt>
        <dd class="text-lg font-medium">{{ fact.value }}</dd>
      </div>
    </dl>
    <div class="rounded-xl bg-raised p-4">
      <p class="text-sm text-muted">{{ t("location") }}</p>
      <p class="font-mono text-sm break-all select-text">{{ server.path }}</p>
    </div>
  </article>
</template>
