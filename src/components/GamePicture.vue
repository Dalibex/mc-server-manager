<script setup lang="ts">
import { onMounted, useTemplateRef } from "vue";
import { ICON } from "../crop";
import type { GameItem, GameItems } from "../gameItems";
import { pictureOf } from "../gamePicture";

const { item, all } = defineProps<{ item: GameItem; all: GameItems }>();
const canvas = useTemplateRef("canvas");

onMounted(async () => {
  // A picture that cannot be read stays empty, and its button has the name
  const paint = await pictureOf(item, all).catch(() => null);
  const context = canvas.value?.getContext("2d");
  if (context) paint?.(context);
});
</script>

<template>
  <canvas ref="canvas" :width="ICON.width" :height="ICON.height" aria-hidden="true" />
</template>
