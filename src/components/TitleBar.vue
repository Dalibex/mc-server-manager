<script setup lang="ts">
import { useI18n } from "vue-i18n";
import { useGameStone } from "../gameStone";
import { preferences } from "../preferences";
import { closeWindow, minimizeWindow, toggleMaximized, useMaximized } from "../windowFrame";
import AppLogo from "./AppLogo.vue";

/** The title bar of the window, in the place of the one of the system. Its buttons do not take the
 * focus, as the ones of the system: the keyboard has its own ways, such as Alt and F4. */
const { t } = useI18n();
const isMaximized = useMaximized();
const stone = useGameStone(() => preferences.value.accent);
</script>

<template>
  <div
    class="title-bar surface flex h-13 shrink-0 items-center gap-3 pl-5 select-none"
    data-tauri-drag-region="deep"
  >
    <AppLogo class="h-8" />
    <p class="min-w-0 flex-1 truncate text-lg font-bold tracking-tight">MC Server Manager</p>
    <!-- The amethyst grows on the border of the page, and the others are whole in the middle. Each
         pixel of the game takes two. -->
    <img
      v-if="stone"
      :src="stone"
      alt=""
      draggable="false"
      class="mr-3 size-8 shrink-0 [image-rendering:pixelated]"
      :class="{ 'self-end': preferences.accent === 'amethyst' }"
    />
    <div class="flex self-stretch" data-tauri-drag-region="false" @mousedown.prevent>
      <button
        type="button"
        tabindex="-1"
        class="window-button"
        :aria-label="t('window.minimize')"
        :title="t('window.minimize')"
        @click="minimizeWindow"
      >
        <svg viewBox="0 0 10 10" class="size-2.5" aria-hidden="true">
          <path d="M0 5.500h10" stroke="currentColor" />
        </svg>
      </button>
      <button
        type="button"
        tabindex="-1"
        class="window-button"
        :aria-label="t(isMaximized ? 'window.restore' : 'window.maximize')"
        :title="t(isMaximized ? 'window.restore' : 'window.maximize')"
        @click="toggleMaximized"
      >
        <svg viewBox="0 0 10 10" class="size-2.5" fill="none" stroke="currentColor" aria-hidden="true">
          <path v-if="isMaximized" d="M2.500 2.500V.5h7v7h-2M.5 2.500h7v7h-7Z" />
          <path v-else d="M.5.5h9v9h-9Z" />
        </svg>
      </button>
      <button
        type="button"
        tabindex="-1"
        class="window-button hover:bg-[#c42b1c]! hover:text-white!"
        :aria-label="t('window.close')"
        :title="t('window.close')"
        @click="closeWindow"
      >
        <svg viewBox="0 0 10 10" class="size-2.5" aria-hidden="true">
          <path d="M0 0l10 10M10 0L0 10" stroke="currentColor" />
        </svg>
      </button>
    </div>
  </div>
</template>
