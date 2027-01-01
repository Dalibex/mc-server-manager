<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import GripDots from "./GripDots.vue";
import MenuButton from "./MenuButton.vue";
import MenuItem from "./MenuItem.vue";
import PanelHelp from "./PanelHelp.vue";
import ServerIcon from "./ServerIcon.vue";
import ServerStatus from "./ServerStatus.vue";
import WarningSign from "./WarningSign.vue";

/** A server in the side panel. */
const { server, status, warning, isCollapsed, group } = defineProps<{
  server: Server;
  status: ServerState | undefined;
  /** What went wrong, or an empty text. */
  warning: string;
  isSelected: boolean;
  isCollapsed: boolean;
  /** The user has it in the air, and here is only its place. */
  isDragged: boolean;
  groups: readonly { id: number; name: string }[];
  /** The one of this server. */
  group: number | null;
}>();
const emit = defineEmits<{
  select: [];
  grab: [event: PointerEvent];
  step: [by: 1 | -1];
  moveTo: [group: number | null];
  newGroup: [];
}>();
const { t } = useI18n();

/** A long name does not fit in the panel. */
const title = computed(() => {
  const state = isCollapsed && t(`state.${status?.state ?? "checking"}`);
  return [server.name, state, warning].filter(Boolean).join(". ");
});

/** Its own group would send it to the end. */
function moveTo(other: number | null) {
  if (other !== group) emit("moveTo", other);
}
</script>

<template>
  <li
    class="group/row flex items-center rounded-lg transition-colors"
    :class="[
      isDragged
        ? 'outline-2 -outline-offset-2 outline-control outline-dashed *:opacity-0'
        : 'hover:bg-raised',
      { 'bg-brand/15!': isSelected && !isDragged },
    ]"
    :data-path="server.path"
  >
    <button
      type="button"
      class="relative flex min-w-0 flex-1 items-center gap-3 rounded-lg py-2 text-left focus-visible:-outline-offset-2"
      :class="isCollapsed ? 'justify-center' : 'pr-3 pl-5.5'"
      :aria-current="isSelected ? 'true' : undefined"
      aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
      :title="title"
      @click="emit('select')"
      @pointerdown="emit('grab', $event)"
      @keydown.alt.up.exact.prevent="emit('step', -1)"
      @keydown.alt.down.exact.prevent="emit('step', 1)"
    >
      <span v-if="!isCollapsed" class="row-grip"><GripDots class="h-3" /></span>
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
      <WarningSign v-if="warning" :class="isCollapsed ? 'absolute top-1 right-1' : 'ml-auto'" />
    </button>
    <MenuButton
      v-if="!isCollapsed"
      class="row-menu"
      :label="t('groups.optionsOf', { name: server.name })"
    >
      <div v-if="groups.length" role="group" :aria-label="t('groups.moveTo')">
        <p class="px-3 pt-1.5 pb-1 text-xs text-muted" aria-hidden="true">
          {{ t("groups.moveTo") }}
        </p>
        <MenuItem
          v-for="{ id, name } in groups"
          :key="id"
          :is-chosen="id === group"
          @click="moveTo(id)"
        >
          {{ name }}
        </MenuItem>
        <MenuItem :is-chosen="group === null" @click="moveTo(null)">
          {{ t("groups.none") }}
        </MenuItem>
      </div>
      <MenuItem @click="emit('newGroup')">{{ t("groups.moveToNew") }}</MenuItem>
      <PanelHelp />
    </MenuButton>
  </li>
</template>
