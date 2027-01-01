<script setup lang="ts">
import { computed, onBeforeUpdate, onUpdated, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, type Server, type ServerState } from "../api";
import { isOn, summaryOf, type Action, type HomeServer } from "../home";
import { useLastTimes } from "../useLastTimes";
import { useReasonText } from "../useReasonText";
import { warningsOf } from "../warnings";
import BannerDialog from "./BannerDialog.vue";
import HomeCard from "./HomeCard.vue";
import HomeRow from "./HomeRow.vue";

/** The start of the app: every server at a glance, first the ones that are on. */
const { servers, states, failures, waiting, restarting, busy } = defineProps<{
  servers: readonly Server[];
  states: ReadonlyMap<string, ServerState>;
  /** Why the last action of each server failed. */
  failures: ReadonlyMap<string, unknown>;
  /** The servers that start when another one closes. In a restart, it is the same one. */
  waiting: ReadonlyMap<string, { other: string }>;
  /** From the order to stop until they start again. */
  restarting: ReadonlySet<string>;
  busy: boolean;
}>();
const emit = defineEmits<{
  open: [server: Server];
  act: [action: Action, server: Server];
  create: [];
}>();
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
  const state = states.get(path);
  const other = waiting.get(path)?.other ?? (state?.willStart ? path : undefined);
  if (other === undefined) return null;
  if (other === path) return t(state && looksClosed(state) ? "startingAgain" : "restarting");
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
/** The page or the core restarts it. */
const willStart = ({ server, state }: HomeServer) =>
  restarting.has(server.path) || state?.willStart === true;
/** In a restart, the server stays in its place while it is off. */
const isUp = (item: HomeServer) => isOn(item.state) || willStart(item);
const isBusy = (item: HomeServer) => busy || waiting.has(item.server.path) || willStart(item);
const on = computed(() => items.value.filter(isUp));
const off = computed(() => items.value.filter((item) => !isUp(item)));
/** Without an answer about any of them, the servers would jump from one list to the other. The
 * states can still be the ones of another folder. */
const isReady = computed(() => items.value.some(({ state }) => state));

const summary = computed(() => {
  if (!isReady.value) return "";
  const { running, playing, areAllOff } = summaryOf(items.value.map(({ state }) => state));
  // In a restart, the server is off only for a moment
  if (areAllOff && !items.value.some(willStart)) return t("home.allOff");
  const texts = running ? [t("home.running", running)] : [];
  if (playing) texts.push(t("home.playing", playing));
  return texts.join(", ");
});
const offTitle = computed(() =>
  t(off.value.every(({ state }) => state?.state === "stopped") ? "home.off" : "home.others"),
);

type Row = InstanceType<typeof HomeCard> | InstanceType<typeof HomeRow>;
/** By the path of the server. A server that changes its place has a new one before the old one
 * goes, so each list has its own. */
const cards = new Map<string, Row>();
const rows = new Map<string, Row>();
function keep(list: Map<string, Row>, path: string, row: unknown) {
  if (row) list.set(path, row as Row);
  else list.delete(path);
}
/** A server that starts or stops changes its place, and the button with the focus disappears. */
let focused: string | null = null;
onBeforeUpdate(() => {
  const active = document.activeElement;
  focused = [...cards, ...rows].find(([, row]) => row.$el.contains(active))?.[0] ?? focused;
});
onUpdated(() => {
  const isLost = () => document.activeElement === document.body;
  if (focused !== null && isLost()) {
    (cards.get(focused) ?? rows.get(focused))?.focus();
    // With Docker, the new button comes some seconds later
    if (isLost()) return;
  }
  focused = null;
});

const changing = shallowRef<Server | null>(null);
</script>

<template>
  <div class="appear flex flex-col gap-6">
    <header class="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
      <div>
        <h2 class="text-2xl font-semibold" tabindex="-1">{{ t("home.heading") }}</h2>
        <p class="min-h-6 text-muted">{{ summary }}</p>
      </div>
      <button type="button" class="btn btn-brand" @click="emit('create')">
        {{ t("newServer.open") }}
      </button>
    </header>
    <template v-if="isReady">
      <ul
        v-if="on.length"
        class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,21rem),1fr))] gap-4"
      >
        <HomeCard
          v-for="item in on"
          :key="item.server.path"
          :ref="(row) => keep(cards, item.server.path, row)"
          :item="item"
          :now="now"
          :busy="isBusy(item)"
          @open="emit('open', item.server)"
          @change-banner="changing = item.server"
          @act="(action) => emit('act', action, item.server)"
        />
      </ul>
      <section v-if="off.length" class="grid gap-3">
        <h3 v-if="on.length" class="font-medium text-muted">{{ offTitle }}</h3>
        <ul class="@container grid gap-3">
          <HomeRow
            v-for="item in off"
            :key="item.server.path"
            :ref="(row) => keep(rows, item.server.path, row)"
            :item="item"
            :times="times.get(item.server.path)"
            :now="now"
            :busy="isBusy(item)"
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
