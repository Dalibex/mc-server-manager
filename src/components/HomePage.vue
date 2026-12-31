<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, type Server, type ServerState } from "../api";
import type { Action, HomeServer } from "../home";
import { useLastTimes } from "../useLastTimes";
import { useReasonText } from "../useReasonText";
import { warningsOf } from "../warnings";
import BannerDialog from "./BannerDialog.vue";
import HomeCard from "./HomeCard.vue";
import HomeRow from "./HomeRow.vue";

/** The start of the app: every server at a glance, first the ones that are on. */
const { servers, states, failures, waiting } = defineProps<{
  servers: readonly Server[];
  states: ReadonlyMap<string, ServerState>;
  /** Why the last action of each server failed. */
  failures: ReadonlyMap<string, unknown>;
  /** The servers that start when another one closes. In a restart, it is the same one. */
  waiting: ReadonlyMap<string, { other: string }>;
  busy: boolean;
}>();
const emit = defineEmits<{ open: [server: Server]; act: [action: Action, server: Server] }>();
const { t } = useI18n();
const reasonOf = useReasonText();

const now = shallowRef(Date.now());
watch(
  () => states,
  () => (now.value = Date.now()),
);
const times = useLastTimes(
  () => servers,
  () => states,
);

function workOf(state: ServerState | undefined) {
  if (!state?.work) return null;
  const { kind, stage, percent } = state.work;
  return stage ? `${t(`work.${kind}`)} (${percent} %)` : t(`work.${kind}`);
}

function waitOf({ path }: Server) {
  const other = waiting.get(path)?.other;
  if (other === undefined) return null;
  if (other === path) return t("restarting");
  return t("waitingFor", { name: servers.find((server) => server.path === other)?.name ?? other });
}

const items = computed<HomeServer[]>(() =>
  servers.map((server) => {
    const state = states.get(server.path);
    const warnings = warningsOf(state, failures.has(server.path)).map((text) => t(text));
    // The last lines of a server that closed by itself are on its page
    const isClosed = state?.state === "stopped" && state.reason?.code === "closed";
    const note = waitOf(server) ?? workOf(state) ?? (isClosed ? null : reasonOf(state));
    return { server, state, warning: warnings.join(". ") || null, note };
  }),
);
/** In a restart, the server stays in its place while it is off. */
const isOn = ({ server, state }: HomeServer) =>
  (state !== undefined && !looksClosed(state)) || waiting.get(server.path)?.other === server.path;
const on = computed(() => items.value.filter(isOn));
const off = computed(() => items.value.filter((item) => !isOn(item)));

const summary = computed(() => {
  const running = on.value.filter(({ state }) => state?.state === "running");
  if (!running.length) return on.value.length ? null : t("home.allOff");
  const playing = running.reduce((sum, { state }) => sum + (state?.players?.online ?? 0), 0);
  const texts = [t("home.running", running.length)];
  if (playing) texts.push(t("home.playing", playing));
  return texts.join(", ");
});

const changing = shallowRef<Server | null>(null);
</script>

<template>
  <div class="appear flex flex-col gap-6">
    <header>
      <h2 class="text-2xl font-semibold">{{ t("home.heading") }}</h2>
      <p class="min-h-6 text-muted">{{ states.size ? summary : "" }}</p>
    </header>
    <!-- Before the first answer, the servers would jump from one list to the other -->
    <template v-if="states.size">
      <ul
        v-if="on.length"
        class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,21rem),1fr))] gap-4"
      >
        <HomeCard
          v-for="item in on"
          :key="item.server.path"
          :item="item"
          :now="now"
          :busy="busy || waiting.has(item.server.path)"
          @open="emit('open', item.server)"
          @change-banner="changing = item.server"
          @act="(action) => emit('act', action, item.server)"
        />
      </ul>
      <section v-if="off.length" class="grid gap-3">
        <h3 v-if="on.length" class="font-medium text-muted">{{ t("home.off") }}</h3>
        <ul class="grid gap-3">
          <HomeRow
            v-for="item in off"
            :key="item.server.path"
            :item="item"
            :times="times.get(item.server.path)"
            :now="now"
            :busy="busy || waiting.has(item.server.path)"
            @open="emit('open', item.server)"
            @change-banner="changing = item.server"
            @act="(action) => emit('act', action, item.server)"
          />
        </ul>
      </section>
    </template>
    <BannerDialog
      v-if="changing"
      :key="changing.path"
      :server="changing"
      @close="changing = null"
    />
  </div>
</template>
