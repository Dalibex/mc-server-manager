<script setup lang="ts">
import { computed } from "vue";
import type { Server } from "../api";
import { LOADER_ICONS } from "../loaderIcons";
import { iconOf } from "../serverIcons";

const { server } = defineProps<{ server: Server }>();
const own = computed(() => iconOf(server));
</script>

<!-- The name of the server is always near. -->
<template>
  <img
    :src="own ?? LOADER_ICONS[server.loader]"
    alt=""
    draggable="false"
    class="shrink-0 object-contain"
    :class="{ 'rounded-md': own }"
  />
</template>
