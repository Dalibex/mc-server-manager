<script setup lang="ts">
import { computed, onScopeDispose, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import PanelButton from "./PanelButton.vue";
import TurnArrow from "./TurnArrow.vue";

/** The search takes a moment so short that the button has to show that it happened. */
const { action, disabled, isCollapsed } = defineProps<{
  /** Returns whether it went well. */
  action: () => Promise<boolean>;
  disabled: boolean;
  isCollapsed: boolean;
}>();
const { t } = useI18n();

const SHORTEST_MS = 600;
const DONE_MS = 1800;

const state = shallowRef<"idle" | "busy" | "done">("idle");
const text = computed(() =>
  t({ idle: "refresh", busy: "refreshing", done: "refreshed" }[state.value]),
);
let timer: ReturnType<typeof setTimeout> | undefined;
onScopeDispose(() => clearTimeout(timer));

async function press() {
  if (state.value === "busy") return;
  clearTimeout(timer);
  state.value = "busy";
  const shown = new Promise((resolve) => setTimeout(resolve, SHORTEST_MS));
  const [isGood] = await Promise.all([action(), shown]);
  state.value = isGood ? "done" : "idle";
  timer = setTimeout(() => (state.value = "idle"), DONE_MS);
}
</script>

<template>
  <PanelButton
    class="btn"
    :class="{ 'text-brand-text': state === 'done' }"
    :text="text"
    :is-collapsed="isCollapsed"
    :disabled="disabled && state !== 'busy'"
    @click="press"
  >
    <path
      v-if="state === 'done'"
      class="appear"
      d="M3 8.5 6.5 12 13 4.500"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
    <g v-else class="origin-center" :class="{ turning: state === 'busy' }">
      <!-- The drawings of the panel have 16 units -->
      <TurnArrow transform="scale(0.6667)" />
    </g>
  </PanelButton>
  <!-- A text inside a button is not read when it changes -->
  <p role="status" class="sr-only">{{ state === "idle" ? "" : text }}</p>
</template>
