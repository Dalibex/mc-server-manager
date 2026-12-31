<script setup lang="ts">
import { computed, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import { useSidePanel } from "../useSidePanel";
import { warningsOf } from "../warnings";
import PanelButton from "./PanelButton.vue";
import ServerIcon from "./ServerIcon.vue";
import ServerStatus from "./ServerStatus.vue";

/** The list of servers and the buttons of the app. Collapsed, it keeps only their icons, so that
 * everything is still at hand. */
const { servers, states, failures, selected } = defineProps<{
  servers: readonly Server[];
  states: ReadonlyMap<string, ServerState>;
  /** Why the last action of each server failed. */
  failures: ReadonlyMap<string, unknown>;
  selected: Server | undefined;
}>();
const emit = defineEmits<{ select: [server: Server]; home: [] }>();
defineSlots<{ default(props: { isCollapsed: boolean }): unknown }>();
const { t } = useI18n();
const id = useId();
const { width, isCollapsed, min, narrowestOpen, highest, resize, reset, toggle, save } =
  useSidePanel();

const rows = computed(() =>
  servers.map((server) => {
    const status = states.get(server.path);
    const warning = warningsOf(status, failures.has(server.path))
      .map((text) => t(text))
      .join(". ");
    const all = [server.name, t(`state.${status?.state ?? "checking"}`), warning];
    const title = isCollapsed.value ? all.filter(Boolean).join(". ") : warning || undefined;
    return { server, status, warning, title };
  }),
);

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
        :class="{ 'bg-raised': servers.length && !selected }"
        :text="t('home.title')"
        :is-collapsed="isCollapsed"
        :aria-current="servers.length && !selected ? 'page' : undefined"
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
    <h1
      :id="`${id}-title`"
      class="pl-3 text-sm font-medium text-muted"
      :class="{ 'sr-only': isCollapsed }"
    >
      {{ t("servers") }}
    </h1>
    <nav class="min-h-0 flex-1 space-y-1 overflow-y-auto" :aria-labelledby="`${id}-title`">
      <button
        v-for="{ server, status, warning, title } in rows"
        :key="server.path"
        type="button"
        class="relative flex w-full items-center gap-3 rounded-lg py-2 text-left transition-colors hover:bg-raised"
        :class="[isCollapsed ? 'justify-center' : 'px-3', { 'bg-raised': server === selected }]"
        :aria-current="server === selected ? 'true' : undefined"
        :title="title"
        @click="emit('select', server)"
      >
        <ServerIcon :server="server" class="size-8" />
        <ServerStatus
          v-if="isCollapsed"
          is-dot
          class="absolute right-1.5 bottom-1.5"
          :status="status"
        />
        <span class="min-w-0" :class="{ 'sr-only': isCollapsed }">
          <span class="block truncate">{{ server.name }}</span>
          <span class="block truncate text-xs text-muted">
            <ServerStatus class="text-text" :status="status" />
            · {{ t(`loader.${server.loader}`) }} {{ server.minecraftVersion }}
          </span>
          <span v-if="warning" class="sr-only">{{ warning }}</span>
        </span>
        <svg
          v-if="warning"
          viewBox="0 0 16 16"
          class="size-4 shrink-0 text-warn"
          :class="isCollapsed ? 'absolute top-1 right-1' : 'ml-auto'"
          aria-hidden="true"
        >
          <path
            class="fill-panel"
            d="M8 2.250 14.500 13.500H1.500Z"
            stroke="currentColor"
            stroke-width="1.500"
            stroke-linejoin="round"
          />
          <path
            d="M8 6.250v3.250M8 11.500v.1"
            stroke="currentColor"
            stroke-width="1.500"
            stroke-linecap="round"
          />
        </svg>
      </button>
    </nav>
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
