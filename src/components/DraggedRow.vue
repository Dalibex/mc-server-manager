<script setup lang="ts">
import type { ServerState } from "../api";
import type { Dragged } from "../usePanelDrag";
import ServerIcon from "./ServerIcon.vue";
import ServerStatus from "./ServerStatus.vue";

/** What the user moves in the side panel. It goes under the pointer, so that the place where it falls
 * stays in sight. */
defineProps<{
  item: Dragged;
  status: ServerState | undefined;
  pointer: { x: number; y: number };
  /** The one of its row. */
  width: number;
  isCollapsed: boolean;
}>();
</script>

<template>
  <div
    class="pointer-events-none fixed top-3 left-3 z-50"
    :style="{ width: `${width}px`, transform: `translate(${pointer.x}px, ${pointer.y}px)` }"
    aria-hidden="true"
  >
    <div
      class="flex -rotate-2 items-center gap-2 rounded-xl border border-control bg-line py-2 shadow-xl shadow-black/40"
      :class="isCollapsed ? 'justify-center' : 'pr-3 pl-1.5'"
    >
      <svg
        v-if="!isCollapsed"
        viewBox="0 0 16 16"
        class="size-4 shrink-0 text-muted"
        fill="currentColor"
      >
        <template v-for="y in [3, 8, 13]" :key="y">
          <circle cx="5.500" :cy="y" r="1.300" />
          <circle cx="10.500" :cy="y" r="1.300" />
        </template>
      </svg>
      <template v-if="item.kind === 'server'">
        <ServerIcon :server="item.server" class="size-8" />
        <span v-if="!isCollapsed" class="min-w-0">
          <span class="block truncate">{{ item.server.name }}</span>
          <span class="block truncate text-xs"><ServerStatus :status="status" /></span>
        </span>
      </template>
      <span v-else class="min-w-0 truncate text-sm font-semibold">{{ item.group.name }}</span>
    </div>
  </div>
</template>
