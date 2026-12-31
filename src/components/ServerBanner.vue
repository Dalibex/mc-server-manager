<script setup lang="ts">
import { computed } from "vue";
import type { Server } from "../api";
import { bannerOf } from "../serverBanners";
import ServerIcon from "./ServerIcon.vue";

/** Without Minecraft on the computer, the colors of the icon make the banner. */
const { server } = defineProps<{ server: Server }>();
const image = computed(() => bannerOf(server));
</script>

<template>
  <div class="relative overflow-hidden bg-line" aria-hidden="true">
    <img v-if="image" :src="image" alt="" draggable="false" class="fade size-full object-cover" />
    <ServerIcon v-else :server="server" class="size-full scale-150 opacity-40 blur-2xl" />
  </div>
</template>

<style scoped>
.fade {
  animation: fade 220ms var(--ease-out);
}

@keyframes fade {
  from {
    opacity: 0;
  }
}
</style>
