<script setup lang="ts">
import { useI18n } from "vue-i18n";
import type { ServerGroup } from "../panelOrder";
import GripDots from "./GripDots.vue";
import MenuButton from "./MenuButton.vue";
import MenuItem from "./MenuItem.vue";
import PanelHelp from "./PanelHelp.vue";
import WarningSign from "./WarningSign.vue";

/** The name of a group, which opens and closes it. */
const { group, warning } = defineProps<{
  group: ServerGroup;
  isCollapsed: boolean;
  /** Only while the group is closed, because the user does not see its servers. The warning says what
   * went wrong in them, or is an empty text. */
  hasRunning: boolean;
  warning: string;
  hasSelected: boolean;
}>();
const emit = defineEmits<{
  toggle: [];
  grab: [event: PointerEvent];
  step: [by: 1 | -1];
  rename: [];
  remove: [];
}>();
const { t } = useI18n();
</script>

<template>
  <div
    class="group/row flex items-center rounded-lg text-muted transition-colors hover:bg-raised"
    :class="{ 'bg-brand/15!': hasSelected }"
  >
    <h2 class="min-w-0 flex-1 text-sm font-semibold">
      <button
        type="button"
        class="relative flex min-h-9 w-full items-center gap-2 rounded-lg text-left focus-visible:-outline-offset-2"
        :class="isCollapsed ? 'justify-center' : 'pr-3 pl-5.5'"
        :aria-expanded="!group.isClosed"
        aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
        :title="[group.name, warning].filter(Boolean).join('. ')"
        @click="emit('toggle')"
        @pointerdown="emit('grab', $event)"
        @keydown.alt.up.exact.prevent="emit('step', -1)"
        @keydown.alt.down.exact.prevent="emit('step', 1)"
      >
        <span v-if="!isCollapsed" class="row-grip"><GripDots class="h-3" /></span>
        <svg
          viewBox="0 0 16 16"
          class="size-4 shrink-0 transition-transform duration-150 ease-out"
          :class="{ '-rotate-90': group.isClosed }"
          aria-hidden="true"
        >
          <path
            d="M4 6l4 4 4-4"
            fill="none"
            stroke="currentColor"
            stroke-width="1.800"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        <span class="min-w-0 truncate" :class="{ 'sr-only': isCollapsed }">{{ group.name }}</span>
        <span
          v-if="hasRunning"
          class="size-2 shrink-0 rounded-full bg-good"
          :class="isCollapsed ? 'absolute right-1.5 bottom-1.5' : 'ml-auto'"
          aria-hidden="true"
        />
        <span v-if="hasRunning" class="sr-only">{{ t("groups.hasRunning") }}</span>
        <WarningSign
          v-if="warning"
          :class="isCollapsed ? 'absolute top-0.5 right-0.5' : { 'ml-auto': !hasRunning }"
        />
        <span v-if="warning" class="sr-only">{{ warning }}</span>
      </button>
    </h2>
    <MenuButton
      v-if="!isCollapsed"
      class="row-menu"
      :label="t('groups.optionsOf', { name: group.name })"
    >
      <MenuItem @click="emit('rename')">{{ t("groups.rename") }}</MenuItem>
      <MenuItem @click="emit('remove')">{{ t("groups.remove") }}</MenuItem>
      <PanelHelp />
    </MenuButton>
  </div>
</template>
