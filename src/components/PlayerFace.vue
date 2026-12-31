<script setup lang="ts">
import { shallowRef, watch } from "vue";
import { skinOf } from "../faces";
import { preferences } from "../preferences";

const { name, uuid } = defineProps<{ name: string; uuid: string | null; isSmall?: boolean }>();

const skin = shallowRef<string | null>(null);
watch(
  () => [name, uuid, preferences.value.showSkins] as const,
  async ([name, uuid, shows], _, onCleanup) => {
    let isOld = false;
    onCleanup(() => (isOld = true));
    skin.value = null;
    if (!shows) return;
    const found = await skinOf(name, uuid);
    if (!isOld) skin.value = found;
  },
  { immediate: true },
);
</script>

<!-- The name is always next to it, so it says nothing to a screen reader. -->
<template>
  <span
    class="face relative block shrink-0 overflow-hidden rounded-md bg-line"
    :class="{ small: isSmall }"
    aria-hidden="true"
  >
    <svg v-if="!skin" viewBox="0 0 8 8" class="size-full text-control" shape-rendering="crispEdges">
      <path fill="currentColor" d="M0 0h8v2H0zM1 4h2v1H1zM5 4h2v1H5zM3 6h2v1H3z" />
    </svg>
    <template v-else>
      <span class="layer appear" :style="{ backgroundImage: `url(${skin})` }" />
      <span class="layer hat appear" :style="{ backgroundImage: `url(${skin})` }" />
    </template>
  </span>
</template>

<style scoped>
.face {
  --face: 2.5rem;

  width: var(--face);
  height: var(--face);
}

.small {
  --face: 2rem;
}

/* A skin is a picture of 64 pixels, with the face in the square of 8 at (8, 8) and the hat over it
   at (40, 8). The old ones have half the height, so only the width sets the size. */
.layer {
  position: absolute;
  inset: 0;
  background-size: 800% auto;
  background-position: calc(-1 * var(--face)) calc(-1 * var(--face));
  image-rendering: pixelated;
}

.hat {
  background-position-x: calc(-5 * var(--face));
}
</style>
