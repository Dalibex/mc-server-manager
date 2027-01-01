<script setup lang="ts">
import { computed, onBeforeUpdate, onUpdated, shallowRef, useTemplateRef, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, type ServerState } from "../api";
import { insideOf } from "../players";
import AppDialog from "./AppDialog.vue";
import TurnArrow from "./TurnArrow.vue";

const { state, names, busy } = defineProps<{
  /** The name of the server. The home page has these buttons for each one. */
  name: string;
  state: ServerState;
  /** The connected players. */
  names: string;
  busy: boolean;
}>();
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
const inside = computed(() => insideOf(state.players, names));

/** The server can close, or start a backup, while the user reads the question. */
const canStillDoIt = computed(() => {
  if (asked.value === "kill") return canKill.value;
  const isOpen = asked.value === "stop" ? !isOff.value : state.state === "running";
  const isFree = state.state !== "stopping" && state.work === null;
  return isOpen && isFree && state.control !== "none";
});
watchEffect(() => {
  if (asked.value && !canStillDoIt.value) asked.value = null;
});

/** The buttons stay enabled meanwhile, because a disabled one loses the focus. */
const isBlocked = computed(() => busy || state.work !== null);

function start() {
  if (!isBlocked.value) emit("start");
}

function ask(action: "stop" | "restart") {
  if (!isBlocked.value && state.state !== "stopping") asked.value = action;
}

const root = useTemplateRef("root");
const main = useTemplateRef("main");
/** The button with the focus can disappear when the state changes, and the one that takes its place
 * gets the focus. It can come a bit later. */
let hadFocus = false;
onBeforeUpdate(() => {
  hadFocus ||= root.value?.contains(document.activeElement) ?? false;
});
onUpdated(() => {
  const isLost = hadFocus && document.activeElement === document.body;
  if (isLost && !main.value) return;
  if (isLost) main.value?.focus({ preventScroll: true });
  hadFocus = false;
});

defineExpose({ focus: () => main.value?.focus({ preventScroll: true }) });

function run(action: Action) {
  asked.value = null;
  if (action === "stop") emit("stop");
  else if (action === "restart") emit("restart");
  else emit("kill");
}
</script>

<template>
  <div ref="root" class="flex flex-wrap items-center gap-2">
    <button
      v-if="isOff"
      ref="main"
      type="button"
      class="btn-round btn-brand"
      :aria-label="`${t('turnOn')}: ${name}`"
      :title="t('turnOn')"
      :aria-disabled="isBlocked"
      @click="start"
    >
      <!-- One unit is one pixel, so the straight edges stay sharp -->
      <svg viewBox="0 0 24 24" class="size-6" aria-hidden="true">
        <path
          d="M7 5.300v13.400a1.200 1.200 0 0 0 1.840 1.020l10.600-6.700a1.200 1.200 0 0 0 0-2.040l-10.600-6.700A1.200 1.200 0 0 0 7 5.300Z"
          fill="currentColor"
        />
      </svg>
    </button>
    <p v-else-if="state.control === 'none' && isKnown" class="text-sm text-muted">
      {{ t(state.state === "starting" ? "wait" : "openedOutside") }}
    </p>
    <button
      v-else-if="isKnown || state.control !== 'none'"
      ref="main"
      type="button"
      class="btn-round text-danger"
      :aria-label="`${t('turnOff')}: ${name}`"
      :title="t('turnOff')"
      :aria-disabled="isBlocked || state.state === 'stopping'"
      @click="ask('stop')"
    >
      <svg viewBox="0 0 24 24" class="size-6" aria-hidden="true">
        <rect x="5" y="5" width="14" height="14" rx="2" fill="currentColor" />
      </svg>
    </button>
    <button
      v-if="state.state === 'running' && state.control !== 'none'"
      type="button"
      class="btn-round"
      :aria-label="`${t('restart')}: ${name}`"
      :title="t('restart')"
      :aria-disabled="isBlocked"
      @click="ask('restart')"
    >
      <svg viewBox="0 0 24 24" class="size-6" aria-hidden="true"><TurnArrow /></svg>
    </button>
    <button v-if="canKill" type="button" class="btn text-danger" @click="asked = 'kill'">
      {{ t("kill.action") }}
    </button>

    <AppDialog v-if="asked === 'kill'" :title="t('kill.title', { name })" @close="asked = null">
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
    <AppDialog v-else-if="asked" :title="t(`confirm.${asked}`, { name })" @close="asked = null">
      <p>{{ t(`confirm.${asked}Text`) }}</p>
      <template v-if="inside === 'counted'">
        <p class="font-medium text-warn">{{ t("playersInside", players) }}</p>
        <p v-if="names" class="break-words">{{ names }}</p>
        <p>{{ t("playersInsideText", players) }}</p>
      </template>
      <p v-else-if="inside === 'named'" class="font-medium break-words text-warn">
        {{ t("playersNamed", { names }) }}
      </p>
      <p v-else-if="inside === 'unknown'" class="font-medium text-warn">
        {{ t("playersUnknown") }}
      </p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="asked = null">{{ t("cancel") }}</button>
        <button type="button" class="btn btn-brand" @click="run(asked)">
          {{ t(asked === "stop" ? "turnOff" : "restart") }}
        </button>
      </template>
    </AppDialog>
  </div>
</template>
