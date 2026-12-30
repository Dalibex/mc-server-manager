<script setup lang="ts">
import type { Server } from "../api";
import { LOADER_ICONS } from "../loaderIcons";

const { loader } = defineProps<{ loader: Server["loader"] }>();
</script>

<!-- The name of the type is always near, so the picture has no text of its own. -->
<template>
  <img :src="LOADER_ICONS[loader]" alt="" draggable="false" class="shrink-0 object-contain" />
</template>
