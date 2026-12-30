<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, type ServerState } from "../api";
import AppDialog from "./AppDialog.vue";

const { state, busy } = defineProps<{ state: ServerState; busy: boolean }>();
const emit = defineEmits<{ start: []; stop: []; restart: []; kill: [] }>();
const { t } = useI18n();

type Action = "stop" | "restart" | "kill";
/** What the user has to confirm. */
const asked = shallowRef<Action | null>(null);

const isOff = computed(() => looksClosed(state));
const canKill = computed(
  () =>
    state.state === "stopping" &&
    state.reason !== null &&
    (state.control === "console" || state.control === "docker"),
);
/** Without a process, there is nothing to stop. The reason of the state explains it. */
const isKnown = computed(() => state.state !== "unknown" || state.port !== null);

const players = computed(() => state.players?.online ?? 0);
const names = computed(() => state.players?.names.join(", ") ?? "");

/** With players inside, the user confirms first. */
function ask(action: "stop" | "restart") {
  if (players.value) asked.value = action;
  else run(action);
}

function run(action: Action) {
  asked.value = null;
  if (action === "stop") emit("stop");
  else if (action === "restart") emit("restart");
  else emit("kill");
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
      @click="ask('stop')"
    >
      {{ t("turnOff") }}
    </button>
    <button
      v-if="state.state === 'running' && state.control !== 'none'"
      type="button"
      class="btn"
      :disabled="busy || state.work !== null"
      @click="ask('restart')"
    >
      {{ t("restart") }}
    </button>
    <button v-if="canKill" type="button" class="btn text-danger" @click="asked = 'kill'">
      {{ t("kill.action") }}
    </button>

    <AppDialog v-if="asked === 'kill'" :title="t('kill.title')" @close="asked = null">
      <p>{{ t("kill.text") }}</p>
      <template #actions>
        <button type="button" class="btn text-danger" @click="run('kill')">
          {{ t("kill.action") }}
        </button>
        <button type="button" class="btn" autofocus @click="asked = null">
          {{ t("kill.wait") }}
        </button>
      </template>
    </AppDialog>
    <AppDialog v-else-if="asked && players" :title="t('playersInside', players)" @close="asked = null">
      <p v-if="names" class="break-words">{{ names }}</p>
      <p>{{ t("playersInsideText") }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="asked = null">{{ t("cancel") }}</button>
        <button type="button" class="btn btn-brand" @click="run(asked)">
          {{ t(asked === "stop" ? "turnOff" : "restart") }}
        </button>
      </template>
    </AppDialog>
  </div>
</template>
