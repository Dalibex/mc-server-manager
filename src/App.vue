<script setup lang="ts">
import {
  computed,
  nextTick,
  onMounted,
  onUnmounted,
  ref,
  useTemplateRef,
  watch,
  watchEffect,
} from "vue";
import { useI18n } from "vue-i18n";
import * as api from "./api";
import { useErrorText } from "./errors";
import { downloadedBytes } from "./javaDownload";
import { serversInOrder } from "./panelOrder";
import { setPreferences, useLook } from "./preferences";
import { orderFailure, savedOrder, setOrder } from "./savedOrder";
import HomePage from "./components/HomePage.vue";
import ServerDetails from "./components/ServerDetails.vue";
import LeaveDialog from "./components/LeaveDialog.vue";
import AppSettings from "./components/AppSettings.vue";
import SidePanel from "./components/SidePanel.vue";
import PanelButton from "./components/PanelButton.vue";
import RefreshButton from "./components/RefreshButton.vue";
import StartDialog from "./components/StartDialog.vue";
import UpdateNotice from "./components/UpdateNotice.vue";
import { loadBanners } from "./serverBanners";
import { loadIcons } from "./serverIcons";
import { hasDrafts } from "./useGameOptions";
import { useKeptPage } from "./useKeptPage";
import { useSelection } from "./useSelection";
import { useStart } from "./useStart";
import { useStates } from "./useStates";
import { useUpdate } from "./useUpdate";

const { t } = useI18n();
const errorText = useErrorText();
useLook();
const folder = ref<string | null>(null);
const servers = ref<api.Server[]>([]);
const orderedServers = computed(() => serversInOrder(savedOrder.value, servers.value));
/** The second half of a restart happens also while the window is minimized. */
const isWaiting = ref(false);
watch(servers, loadIcons);
watch(servers, loadBanners);
const { states, refreshStates } = useStates(servers, isWaiting);
const starting = useStart({ servers, states, refresh: refreshStates });
const { blocked, busy, waiting, restarting, failures } = starting;
watchEffect(() => (isWaiting.value = waiting.value.size > 0));
// The window can close while the page has something that is not in the core
useKeptPage({
  isWorking: () => isWaiting.value || busy.value,
  hasDrafts: () => hasDrafts.value,
  hasProblem: () => failures.value.size > 0 || blocked.value !== null,
  problemCount: () => starting.problemCount.value,
});
const { selected, select, goHome } = useSelection(servers);
const page = useTemplateRef("page");
watch(
  () => selected.value?.path,
  async () => {
    await nextTick();
    if (!page.value) return;
    page.value.scrollTop = 0;
    // The button that opened this page has gone, and a screen reader has to notice the change
    if (document.activeElement !== document.body) return;
    page.value.querySelector("h2")?.focus({ preventScroll: true });
  },
);
const loading = ref(true);
const error = ref<string | null>(null);

async function dismiss(server: api.Server) {
  await api.forgetResult(server);
  refreshStates();
}

/** The app has their consoles, so they must stay in the list. */
const hasOwnServers = computed(() =>
  [...states.value.values()].some((state) => state.control === "console"),
);
/** Until its first state arrives, a server can also be one of them. */
const isChecking = computed(() => servers.value.some(({ path }) => !states.value.has(path)));

const { status: update, failure: updateFailure, install: installUpdate } = useUpdate();
/** The app must close to install its new version, and something would stop or be lost. */
const cannotClose = computed(
  () =>
    hasOwnServers.value ||
    isWaiting.value ||
    busy.value ||
    hasDrafts.value ||
    downloadedBytes.value !== null ||
    [...states.value.values()].some((state) => state.work),
);

/** The server that must close before the chosen one starts. */
const waitingFor = computed(() => {
  const other = selected.value && waiting.value.get(selected.value.path)?.other;
  return other === undefined ? null : nameOf(other);
});

const nameOf = (path: string) =>
  servers.value.find((server) => server.path === path)?.name ?? path;

async function run(action: () => Promise<void>, failed: "error" | "settingsError" = "error") {
  loading.value = true;
  error.value = null;
  try {
    await action();
  } catch (reason) {
    error.value = `${t(failed)}: ${errorText(reason)}`;
  } finally {
    loading.value = false;
  }
}

const refresh = () =>
  run(async () => {
    if (folder.value) servers.value = await api.listServers();
  });

async function refreshAndTell() {
  await refresh();
  return error.value === null;
}

/** Another program can have the file open for a moment. */
let hasSettings = false;
async function readSettings() {
  const settings = await api.loadSettings();
  setPreferences(settings);
  setOrder(settings.panel);
  hasSettings = true;
  return settings;
}

const chooseFolder = () =>
  run(async () => {
    const chosen = await api.chooseFolder();
    if (!chosen) return;
    // The servers go in their groups. Without them, the app says it when the user moves something.
    if (!hasSettings) await readSettings().catch(() => undefined);
    servers.value = chosen.servers;
    folder.value = chosen.folder;
  });

/** The user tried it from the hidden icon, and the app has a question about it. */
async function startWanted() {
  if (!servers.value.length) return;
  const wanted = await api.takeWantedStart().catch(() => null);
  const server = servers.value.find(({ path }) => path === wanted);
  if (!server) return;
  select(server);
  void starting.start(server);
}
const listening = [
  api.onStartWanted(() => void startWanted()),
  api.onPageCheck(() => void api.closingQuestionIsOpen()),
];
onUnmounted(async () => (await Promise.all(listening)).forEach((stop) => stop()));

onMounted(async () => {
  await run(async () => {
    folder.value = (await readSettings()).serversFolder;
  }, "settingsError");
  if (!folder.value) return;
  await refresh();
  await startWanted();
});
</script>

<template>
  <div class="flex h-screen">
    <SidePanel
      :servers="servers"
      :states="states"
      :failures="failures"
      :selected="selected"
      @select="select"
      @home="goHome"
    >
      <template #default="{ isCollapsed }">
        <UpdateNotice
          v-if="update?.next"
          :status="update"
          :failure="updateFailure"
          :is-busy="cannotClose"
          :is-collapsed="isCollapsed"
          @install="installUpdate"
        />
        <template v-if="folder">
          <RefreshButton
            :action="refreshAndTell"
            :disabled="loading"
            :is-collapsed="isCollapsed"
          />
          <PanelButton
            class="btn"
            :text="t('changeFolder')"
            :note="hasOwnServers ? t('stopToChangeFolder') : undefined"
            :is-collapsed="isCollapsed"
            :disabled="loading || hasOwnServers || isWaiting || isChecking"
            @click="chooseFolder"
          >
            <path
              d="M1.750 4.500V12a1.250 1.250 0 0 0 1.250 1.250h10A1.250 1.250 0 0 0 14.250 12V6A1.250 1.250 0 0 0 13 4.750H8L6.500 2.750H3A1.250 1.250 0 0 0 1.750 4Z"
              fill="none"
              stroke="currentColor"
              stroke-width="1.500"
              stroke-linejoin="round"
            />
          </PanelButton>
          <p v-if="hasOwnServers && !isCollapsed" class="px-3 text-xs text-muted">
            {{ t("stopToChangeFolder") }}
          </p>
        </template>
        <AppSettings :is-collapsed="isCollapsed" :version="update?.current" />
      </template>
    </SidePanel>

    <main ref="page" class="min-w-0 flex-1 overflow-y-auto p-6 [scrollbar-gutter:stable]">
      <p v-if="error" role="alert" class="mb-4 rounded-xl border border-warn p-4 text-warn">
        {{ error }}
      </p>
      <p v-if="orderFailure" role="alert" class="mb-4 rounded-xl border border-warn p-4 text-warn">
        {{ t("groups.notSaved") }}: {{ errorText(orderFailure) }}
      </p>
      <p v-if="loading && !servers.length" class="text-muted">{{ t("loading") }}</p>
      <ServerDetails
        v-else-if="selected"
        :server="selected"
        :state="states.get(selected.path)"
        :busy="busy"
        :failure="failures.has(selected.path) ? errorText(failures.get(selected.path)) : null"
        :waiting-for="waitingFor"
        @start="starting.start(selected)"
        @stop="starting.stop(selected)"
        @restart="starting.restart(selected)"
        @kill="starting.kill(selected)"
        @cancel="starting.stopWaiting(selected)"
        @changed="refreshStates"
        @rescan="refresh"
        @dismiss="dismiss(selected)"
        @forget-failure="starting.forgetFailure(selected)"
      />
      <HomePage
        v-else-if="servers.length"
        :servers="orderedServers"
        :states="states"
        :failures="failures"
        :waiting="waiting"
        :restarting="restarting"
        :busy="busy"
        @open="select"
        @act="(action, server) => starting[action](server)"
      />
      <section
        v-else-if="!error || !folder"
        class="mx-auto grid h-full max-w-md content-center justify-items-center gap-4 text-center"
      >
        <h2 class="text-2xl font-semibold">
          {{ folder ? t("emptyTitle") : t("welcomeTitle") }}
        </h2>
        <p class="text-muted">{{ folder ? t("emptyText") : t("welcomeText") }}</p>
        <button type="button" class="btn btn-brand" @click="chooseFolder">
          {{ t("chooseFolder") }}
        </button>
      </section>
    </main>

    <StartDialog
      v-if="blocked"
      :key="`${blocked.server.path} ${blocked.problem.kind}`"
      :server="blocked.server"
      :servers="servers"
      :problem="blocked.problem"
      @close="starting.cancel"
      @retry="starting.retry"
      @accept-eula="starting.acceptEulaAndStart"
      @stop-other="starting.stopOtherAndStart"
    />
    <LeaveDialog
      :has-servers="hasOwnServers"
      :has-drafts="hasDrafts"
      :is-restarting="isWaiting"
      @stop="starting.stopAllWaiting"
    />
  </div>
</template>
