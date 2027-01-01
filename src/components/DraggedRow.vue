<script setup lang="ts">
import type { ServerState } from "../api";
import type { Dragged } from "../usePanelDrag";
import GripDots from "./GripDots.vue";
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
      :class="isCollapsed ? 'justify-center' : 'px-3'"
    >
      <GripDots v-if="!isCollapsed" class="h-3.5 shrink-0 text-muted" />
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
