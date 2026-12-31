<script setup lang="ts">
import { computed, nextTick, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { isNoise, type ConsoleLine } from "../useConsole";

const { lines, label } = defineProps<{ lines: readonly ConsoleLine[]; label: string }>();
const { t } = useI18n();
const id = useId();

const COLORS = {
  command: "text-brand",
  mine: "text-brand",
  error: "text-danger",
  warning: "text-warn",
  normal: "",
};
const LEVELS = ["all", "mine", "warning", "error"] as const;
type Level = (typeof LEVELS)[number];

const level = shallowRef<Level>("all");
const search = shallowRef("");
const isFiltered = computed(() => level.value !== "all" || search.value.trim() !== "");

const shown = computed(() => {
  const words = search.value.trim().toLowerCase();
  if (!isFiltered.value) return lines.filter(({ text }) => !isNoise(text));
  const isInLevel = ({ kind }: ConsoleLine) => {
    if (level.value === "all") return true;
    if (level.value === "mine") return kind === "mine" || kind === "command";
    return kind === "error" || (level.value === "warning" && kind === "warning");
  };
  return lines.filter((line) => isInLevel(line) && line.text.toLowerCase().includes(words));
});

const output = useTemplateRef("output");
const followsEnd = shallowRef(true);

function noticeScroll() {
  const box = output.value;
  if (box) followsEnd.value = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
}

function goToEnd() {
  output.value?.scrollTo({ top: output.value.scrollHeight });
  followsEnd.value = true;
}

watch(
  shown,
  async () => {
    if (!followsEnd.value) return;
    await nextTick();
    goToEnd();
  },
  { immediate: true },
);
</script>

<template>
  <section class="flex min-h-0 flex-col gap-2" :aria-labelledby="`${id}-title`">
    <div class="flex min-h-8 flex-wrap items-center gap-2">
      <h3 :id="`${id}-title`" class="mr-auto font-medium">{{ t("console.log") }}</h3>
      <div class="flex gap-1.5" role="group" :aria-label="t('console.levels')">
        <button
          v-for="name in LEVELS"
          :key="name"
          type="button"
          class="chip"
          :aria-pressed="name === level"
          :title="t(`console.levelTitle.${name}`)"
          @click="level = name"
        >
          {{ t(`console.level.${name}`) }}
        </button>
      </div>
      <input
        v-model="search"
        type="search"
        class="field w-0 min-w-24 flex-1 py-1 text-sm @3xl:max-w-48"
        autocomplete="off"
        spellcheck="false"
        :aria-label="t('console.search')"
        :placeholder="t('console.search')"
      />
    </div>
    <div class="relative min-h-40 flex-1">
      <div
        ref="output"
        class="always-dark absolute inset-0 overflow-auto rounded-xl bg-panel p-4 font-mono text-xs leading-5 select-text"
        role="log"
        aria-live="off"
        tabindex="0"
        :aria-label="label"
        @scroll.passive="noticeScroll"
      >
        <p v-if="!shown.length" class="text-muted">
          {{ t(isFiltered ? "console.noMatch" : "console.empty") }}
        </p>
        <p
          v-for="line in shown"
          :key="line.key"
          class="min-h-5 whitespace-pre-wrap break-words"
          :class="COLORS[line.kind]"
        >
          {{ line.text }}
        </p>
      </div>
      <button
        v-if="!followsEnd"
        type="button"
        class="btn absolute right-6 bottom-4 border border-line text-sm"
        @click="goToEnd"
      >
        {{ t("console.toEnd") }}
      </button>
    </div>
  </section>
</template>
