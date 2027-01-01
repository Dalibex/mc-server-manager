<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { parseMotd, type MotdPart } from "../motd";
import { startPolling } from "../polling";
import { preferences } from "../preferences";
import { isWindowVisible } from "../windowVisible";

/** One row of the list of servers of the game, drawn by us. */
const { text, name, players, icon } = defineProps<{
  text: string;
  name: string;
  players: string;
  icon: string | null;
}>();

/** How long the letters move after each change. The game runs on this computer too. */
const MOVING_MS = 4000;
const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#$%&*+=?";
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

const lines = computed(() => parseMotd(text));
/** The lines with other letters in the obfuscated parts, while they move. */
const scrambled = shallowRef<MotdPart[][] | null>(null);
// The game shows two lines, so the row keeps its height when one is empty
const shown = computed(() => {
  const [first = [], second = []] = scrambled.value ?? lines.value;
  return [first, second];
});

const randomLetter = () => LETTERS[Math.floor(Math.random() * LETTERS.length)];
const scramble = (part: MotdPart): MotdPart =>
  part.obfuscated
    ? { ...part, text: Array.from(part.text, (l) => (l === " " ? l : randomLetter())).join("") }
    : part;

function decoration({ underlined, strikethrough }: MotdPart) {
  // Both use the same property, so two classes would not work
  return [underlined && "underline", strikethrough && "line-through"].filter(Boolean).join(" ");
}

watch(
  lines,
  (lines, _, onCleanup) => {
    scrambled.value = null;
    if (!lines.some((line) => line.some((part) => part.obfuscated))) return;
    const polling = startPolling({
      task: async () => {
        const isStill = reducedMotion.matches || !preferences.value.animations;
        scrambled.value = isStill ? null : lines.map((line) => line.map(scramble));
      },
      pause: 80,
      isVisible: isWindowVisible,
    });
    const rest = setTimeout(polling.stop, MOVING_MS);
    onCleanup(() => {
      clearTimeout(rest);
      polling.stop();
    });
  },
  { immediate: true },
);
</script>

<template>
  <div aria-hidden="true" class="always-dark flex max-w-lg gap-3 rounded-lg bg-base p-3 font-mono text-sm [font-variant-emoji:text]">
    <img v-if="icon" :src="icon" alt="" class="size-16 shrink-0" />
    <svg v-else viewBox="0 0 64 64" class="size-16 shrink-0 rounded bg-line text-muted">
      <path fill="currentColor" d="M16 20h32v10H16zm0 14h32v10H16z" />
    </svg>
    <div class="min-w-0 flex-1">
      <div class="flex justify-between gap-3">
        <span class="truncate text-white">{{ name }}</span>
        <span class="shrink-0 text-[#AAAAAA]">{{ players }}</span>
      </div>
      <p
        v-for="(line, row) in shown"
        :key="row"
        class="h-5 overflow-hidden leading-5 whitespace-pre text-[#AAAAAA]"
      >
        <span
          v-for="(part, index) in line"
          :key="index"
          :class="{ 'font-bold': part.bold, italic: part.italic }"
          :style="{ color: part.color ?? undefined, textDecorationLine: decoration(part) }"
          >{{ part.text }}</span
        >
      </p>
    </div>
  </div>
</template>
