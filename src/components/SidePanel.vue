<script setup lang="ts">
import { shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import { useSidePanel } from "../useSidePanel";
import PanelButton from "./PanelButton.vue";
import ServerList from "./ServerList.vue";

/** The list of servers and the buttons of the app. Collapsed, it keeps only their icons, so that
 * everything is still at hand. */
defineProps<{
  servers: readonly Server[];
  states: ReadonlyMap<string, ServerState>;
  /** Why the last action of each server failed. */
  failures: ReadonlyMap<string, unknown>;
  selected: Server | undefined;
  /** The start of the app is on the screen. */
  isHome: boolean;
}>();
const emit = defineEmits<{ select: [server: Server]; home: [] }>();
defineSlots<{
  /** What makes a new server. It is far from the button of the groups, so that nobody mixes them up. */
  create(props: { isCollapsed: boolean }): unknown;
  default(props: { isCollapsed: boolean }): unknown;
}>();
const { t } = useI18n();
const { width, isCollapsed, min, narrowestOpen, highest, resize, reset, toggle, save } =
  useSidePanel();

/** The pointer is not always on the middle of the border. */
let offset = 0;
const isMoving = shallowRef(false);

function grab(event: PointerEvent) {
  if (event.button !== 0 || !(event.currentTarget instanceof HTMLElement)) return;
  event.currentTarget.setPointerCapture(event.pointerId);
  offset = width.value - event.clientX;
  isMoving.value = true;
}

function move(event: PointerEvent) {
  if (isMoving.value) resize(event.clientX + offset);
}

function release() {
  if (!isMoving.value) return;
  isMoving.value = false;
  save();
}

const STEP = 16;
function press(event: KeyboardEvent) {
  if (event.key === "Enter") return collapseOrOpen();
  const next = {
    ArrowLeft: width.value - STEP,
    // The first step opens a collapsed panel
    ArrowRight: isCollapsed.value ? narrowestOpen : width.value + STEP,
    Home: min,
    End: highest.value,
  }[event.key];
  if (next === undefined) return;
  event.preventDefault();
  resize(next);
  save();
}

function collapseOrOpen() {
  toggle();
  save();
}

function restoreWidth() {
  reset();
  save();
}
</script>

<template>
  <aside
    class="relative flex min-h-0 shrink-0 flex-col gap-3 border-r border-line bg-panel py-3"
    :class="isCollapsed ? 'px-2' : 'px-3'"
    :style="{ width: `${width}px` }"
  >
    <div class="flex items-center gap-2" :class="{ 'flex-col-reverse': isCollapsed }">
      <PanelButton
        class="rounded-lg py-2 transition-colors hover:bg-raised"
        :class="{ 'bg-raised': isHome }"
        :text="t('home.title')"
        :is-collapsed="isCollapsed"
        :aria-current="isHome ? 'page' : undefined"
        @click="emit('home')"
      >
        <path
          d="M1.750 7.500 8 2.250l6.250 5.250M3.750 6v7.250h8.500V6"
          fill="none"
          stroke="currentColor"
          stroke-width="1.500"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </PanelButton>
      <button
        type="button"
        class="grid size-8 shrink-0 place-items-center rounded-lg text-muted transition-colors hover:bg-raised hover:text-text"
        :aria-expanded="!isCollapsed"
        :aria-label="t(isCollapsed ? 'panel.open' : 'panel.collapse')"
        :title="t(isCollapsed ? 'panel.open' : 'panel.collapse')"
        @click="collapseOrOpen"
      >
        <svg viewBox="0 0 16 16" class="size-4" aria-hidden="true">
          <rect
            x="1.750"
            y="2.750"
            width="12.500"
            height="10.500"
            rx="2"
            fill="none"
            stroke="currentColor"
            stroke-width="1.500"
          />
          <path v-if="isCollapsed" d="M6 3v10" stroke="currentColor" stroke-width="1.500" />
          <path v-else d="M2.500 3.500H6v9H2.500Z" fill="currentColor" />
        </svg>
      </button>
    </div>
    <slot name="create" :is-collapsed="isCollapsed" />
    <ServerList
      :servers="servers"
      :states="states"
      :failures="failures"
      :selected="selected"
      :is-collapsed="isCollapsed"
      @select="(server) => emit('select', server)"
    />
    <div class="grid gap-2"><slot :is-collapsed="isCollapsed" /></div>
    <div
      class="group absolute inset-y-0 -right-1.5 z-10 flex w-3 cursor-col-resize touch-none justify-center"
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      :aria-label="t('panel.width')"
      :aria-valuenow="width"
      :aria-valuemin="min"
      :aria-valuemax="highest"
      :title="t('panel.widthHelp')"
      @pointerdown="grab"
      @pointermove="move"
      @pointerup="release"
      @pointercancel="release"
      @lostpointercapture="release"
      @dblclick="restoreWidth"
      @keydown="press"
    >
      <span
        class="w-0.5 transition-colors group-hover:bg-brand"
        :class="{ 'bg-brand': isMoving }"
        aria-hidden="true"
      />
    </div>
  </aside>
</template>
