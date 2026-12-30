<script setup lang="ts">
import type { Server } from "../api";
import fabric from "../assets/loaders/fabric.png";
import forge from "../assets/loaders/forge.svg";
import neoforge from "../assets/loaders/neoforge.svg";
import paper from "../assets/loaders/paper.svg";
import unknown from "../assets/loaders/unknown.svg";
import vanilla from "../assets/loaders/vanilla.svg";

const { loader } = defineProps<{ loader: Server["loader"] }>();

const ICONS = { vanilla, fabric, forge, neoforge, paper, unknown };
</script>

<!-- The name of the type is always near, so the picture has no text of its own. -->
<template>
  <img :src="ICONS[loader]" alt="" draggable="false" class="shrink-0 object-contain" />
</template>
