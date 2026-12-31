<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { UpdateStatus } from "../api";
import { useErrorText } from "../errors";
import AppDialog from "./AppDialog.vue";
import PanelButton from "./PanelButton.vue";

/** A new version is ready. It waits while the app has something open, because the app must close. */
const { status, failure, isBusy } = defineProps<{
  status: UpdateStatus;
  /** Why the last try failed. */
  failure: { error: unknown } | null;
  /** A server of the app is open, or something would be lost. */
  isBusy: boolean;
  isCollapsed: boolean;
}>();
const emit = defineEmits<{ install: [] }>();
const { t } = useI18n();
const errorText = useErrorText();

const note = computed(() => (isBusy ? t("update.busy") : t("update.text")));
const failed = computed(() =>
  failure ? `${t("update.failed")}: ${errorText(failure.error)}` : null,
);
</script>

<template>
  <div v-if="status.next" class="appear grid gap-2">
    <PanelButton
      class="btn btn-brand"
      :text="t('update.install', { version: status.next })"
      :note="failed ?? note"
      :is-collapsed="isCollapsed"
      :disabled="isBusy || status.isInstalling"
      @click="emit('install')"
    >
      <path
        d="M8 2.250v7.500M4.750 6.750 8 10l3.250-3.250M2.750 13.250h10.500"
        fill="none"
        stroke="currentColor"
        stroke-width="1.700"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </PanelButton>
    <p v-if="!isCollapsed" class="px-3 text-xs text-muted">{{ note }}</p>
    <p
      v-if="failed"
      role="alert"
      class="px-3 text-xs wrap-anywhere text-warn"
      :class="{ 'sr-only': isCollapsed }"
    >
      {{ failed }}
    </p>
    <!-- It ends by itself, so Escape has nothing to close -->
    <AppDialog
      v-if="status.isInstalling"
      :title="t('update.installing')"
      @cancel="(event: Event) => event.preventDefault()"
    >
      <p>{{ t("update.installingText", { version: status.next }) }}</p>
      <div class="busy-track is-busy" aria-hidden="true" />
    </AppDialog>
  </div>
</template>
