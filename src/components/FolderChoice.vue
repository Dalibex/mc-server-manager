<script setup lang="ts">
import { onMounted, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { serversFolders, type FolderOffer } from "../api";

/** Before the user has a folder for the servers: the one that they already have, or a new one. The
 * buttons keep the focus while the app is busy, because the user comes back to them. */
const { busy } = defineProps<{ busy: boolean }>();
const emit = defineEmits<{ choose: []; create: [place: FolderOffer["place"]] }>();
const { t } = useI18n();

const offers = shallowRef<FolderOffer[]>([]);
onMounted(async () => {
  // Without them, the user can still choose a folder
  offers.value = await serversFolders().catch(() => []);
});
</script>

<template>
  <section class="mx-auto grid min-h-full max-w-xl content-center gap-6">
    <div class="grid justify-items-center gap-4 text-center">
      <h2 class="text-2xl font-semibold">{{ t("welcomeTitle") }}</h2>
      <p class="text-muted">{{ t("folders.text") }}</p>
      <button
        type="button"
        class="btn btn-brand"
        :aria-disabled="busy"
        @click="busy || emit('choose')"
      >
        {{ t("chooseFolder") }}
      </button>
    </div>
    <div v-if="offers.length" class="appear grid gap-3">
      <p class="text-center text-muted">{{ t("folders.none") }}</p>
      <button
        v-for="{ place, path } in offers"
        :key="place"
        type="button"
        class="server-card grid gap-1 p-4 text-left aria-disabled:opacity-60"
        :aria-disabled="busy"
        @click="busy || emit('create', place)"
      >
        <span class="flex flex-wrap items-center gap-x-3 gap-y-1 font-medium">
          {{ t(`folders.${place}`) }}
          <span
            v-if="place === 'home'"
            class="rounded-full border border-brand px-2 text-xs font-normal"
          >
            {{ t("folders.recommended") }}
          </span>
        </span>
        <span class="font-mono text-sm break-all text-muted">{{ path }}</span>
      </button>
    </div>
  </section>
</template>
