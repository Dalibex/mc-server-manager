<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { useCopy } from "../useCopy";

/** An address that the user gives to somebody else. */
const { address } = defineProps<{ address: string }>();
const { t } = useI18n();
const { copy, result } = useCopy();

const text = computed(() => t(result.value === "copied" ? "invite.copied" : "invite.copy"));
</script>

<template>
  <div class="grid gap-1">
    <div class="flex flex-wrap items-center gap-2 rounded-lg bg-base py-1.5 pr-1.5 pl-3">
      <p class="min-w-0 flex-1 basis-48 font-mono wrap-anywhere select-text">{{ address }}</p>
      <button
        type="button"
        class="btn min-w-24"
        :aria-label="`${text}: ${address}`"
        @click="copy(address)"
      >
        {{ text }}
      </button>
    </div>
    <!-- A text inside a button is not read when it changes -->
    <p role="status" class="sr-only">{{ result === "copied" ? text : "" }}</p>
    <p v-if="result === 'failed'" role="alert" class="text-sm text-warn">
      {{ t("invite.copyFailed") }}
    </p>
  </div>
</template>
