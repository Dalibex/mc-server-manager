<script setup lang="ts">
import PlayerFace from "./PlayerFace.vue";

defineProps<{
  name: string;
  uuid: string | null;
  /** When the player was here. */
  detail: string;
  isOnline: boolean;
  badges: readonly string[];
}>();
</script>

<template>
  <li class="flex flex-wrap items-center gap-3 rounded-xl bg-raised p-3">
    <span class="relative">
      <PlayerFace :name="name" :uuid="uuid" />
      <span
        v-if="isOnline"
        class="absolute -right-1 -bottom-1 size-3 rounded-full border-2 border-raised bg-brand"
        aria-hidden="true"
      />
    </span>
    <div class="min-w-32 flex-1">
      <p class="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span class="font-medium break-all">{{ name }}</span>
        <span
          v-for="badge in badges"
          :key="badge"
          class="rounded-md bg-line px-1.5 py-0.5 text-xs whitespace-nowrap"
        >
          {{ badge }}
        </span>
      </p>
      <p class="text-sm text-muted">{{ detail }}</p>
    </div>
    <slot />
  </li>
</template>
