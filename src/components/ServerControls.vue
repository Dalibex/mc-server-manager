<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, type ServerState } from "../api";
import AppDialog from "./AppDialog.vue";

const { state, busy } = defineProps<{ state: ServerState; busy: boolean }>();
const emit = defineEmits<{ start: []; stop: []; kill: [] }>();
const { t } = useI18n();

const asksToKill = shallowRef(false);

const isOff = computed(() => looksClosed(state));
const canKill = computed(
  () =>
    state.state === "stopping" &&
    state.reason !== null &&
    (state.control === "console" || state.control === "docker"),
);
/** Without a process, there is nothing to stop. The reason of the state explains it. */
const isKnown = computed(() => state.state !== "unknown" || state.port !== null);

function kill() {
  asksToKill.value = false;
  emit("kill");
}
</script>

<template>
  <div class="flex flex-wrap items-center gap-2">
    <button
      v-if="isOff"
      type="button"
      class="btn btn-brand"
      :disabled="busy || state.work !== null"
      @click="emit('start')"
    >
      {{ t("turnOn") }}
    </button>
    <p v-else-if="state.control === 'none' && isKnown" class="text-sm text-muted">
      {{ t(state.state === "starting" ? "wait" : "openedOutside") }}
    </p>
    <button
      v-else-if="isKnown || state.control !== 'none'"
      type="button"
      class="btn"
      :disabled="busy || state.work !== null || state.state === 'stopping'"
      @click="emit('stop')"
    >
      {{ t("turnOff") }}
    </button>
    <button v-if="canKill" type="button" class="btn text-danger" @click="asksToKill = true">
      {{ t("kill.action") }}
    </button>

    <AppDialog v-if="asksToKill" :title="t('kill.title')" @close="asksToKill = false">
      <p>{{ t("kill.text") }}</p>
      <template #actions>
        <button type="button" class="btn text-danger" @click="kill">{{ t("kill.action") }}</button>
        <button type="button" class="btn" autofocus @click="asksToKill = false">
          {{ t("kill.wait") }}
        </button>
      </template>
    </AppDialog>
  </div>
</template>
