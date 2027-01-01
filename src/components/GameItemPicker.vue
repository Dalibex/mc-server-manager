<script setup lang="ts">
import { computed, onMounted, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import { ICON } from "../crop";
import { findItems, loadGameItems, type GameItem, type GameItems } from "../gameItems";
import { pictureOf } from "../gamePicture";
import { drawPicture } from "../picture";
import GamePicture from "./GamePicture.vue";

/** The items and the blocks of the Minecraft on this computer. Without it, there is nothing. */
defineProps<{
  /** The item that is the icon now. */
  chosen: string | null;
}>();
const emit = defineEmits<{ choose: [item: GameItem, make: () => Promise<Uint8Array>] }>();
const { t, locale } = useI18n();
const id = useId();

/** More of them do not help to find one, and each one is a drawing. */
const MOST = 60;

const all = shallowRef<GameItems | null>(null);
const search = shallowRef("");
const found = computed(() => (all.value ? findItems(all.value.items, search.value) : []));
const shown = computed(() => found.value.slice(0, MOST));

onMounted(async () => {
  // The rest of the window works without the game
  all.value = await loadGameItems(locale.value).catch(() => null);
});

function choose(item: GameItem) {
  const items = all.value;
  if (items) emit("choose", item, async () => drawPicture(ICON, await pictureOf(item, items)));
}
</script>

<template>
  <div v-if="all?.items.length" class="grid gap-2" role="group" :aria-labelledby="`${id}-title`">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <label :id="`${id}-title`" :for="`${id}-search`">{{ t("icon.game") }}</label>
      <input
        :id="`${id}-search`"
        v-model="search"
        type="search"
        class="field w-48 py-1 text-sm text-text"
        autocomplete="off"
        spellcheck="false"
        :placeholder="t('icon.gameSearch')"
        :aria-describedby="`${id}-count`"
      />
    </div>
    <ul v-if="shown.length" class="flex max-h-36 flex-wrap gap-1.5 overflow-y-auto p-0.5">
      <li v-for="item in shown" :key="item.id">
        <button
          type="button"
          class="grid size-12 place-items-center rounded-lg border border-line bg-raised transition-colors hover:border-brand/45 aria-pressed:border-2 aria-pressed:border-brand"
          :aria-pressed="item.id === chosen"
          :aria-label="item.name"
          :title="item.name"
          @click="choose(item)"
        >
          <GamePicture :item="item" :all="all" class="size-8" />
        </button>
      </li>
    </ul>
    <p :id="`${id}-count`" class="text-sm" role="status">
      <template v-if="!found.length">{{ t("icon.gameNone") }}</template>
      <template v-else-if="!search.trim()">
        {{ t("icon.gameMore", { count: all.items.length }) }}
      </template>
      <template v-else-if="found.length > MOST">
        {{ t("icon.gameTooMany", found.length - MOST) }}
      </template>
      <template v-else>{{ t("icon.gameFound", found.length) }}</template>
    </p>
  </div>
</template>
