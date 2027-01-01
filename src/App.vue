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
import { cancelNewServer, creation, creationFailure, failedCreations } from "./newServer";
import { setPreferences, useLook } from "./preferences";
import { orderFailure, savedOrder, setOrder } from "./savedOrder";
import HomePage from "./components/HomePage.vue";
import ServerDetails from "./components/ServerDetails.vue";
import LeaveDialog from "./components/LeaveDialog.vue";
import AppSettings from "./components/AppSettings.vue";
import FolderChoice from "./components/FolderChoice.vue";
import NewServer from "./components/NewServer.vue";
import SidePanel from "./components/SidePanel.vue";
import PanelButton from "./components/PanelButton.vue";
import RefreshButton from "./components/RefreshButton.vue";
import StartDialog from "./components/StartDialog.vue";
import TitleBar from "./components/TitleBar.vue";
import UpdateNotice from "./components/UpdateNotice.vue";
import { loadBanners } from "./serverBanners";
import { loadIcons } from "./serverIcons";
import { hasDrafts } from "./useGameOptions";
import { useKeptPage } from "./useKeptPage";
import { useNewServer } from "./useNewServer";
import { useSelection } from "./useSelection";
import { useStart } from "./useStart";
import { useStates } from "./useStates";
import { useUpdate } from "./useUpdate";
import { tryWantedStarts } from "./wantedStarts";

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
const isWorking = () => isWaiting.value || busy.value;
useKeptPage({
  isWorking: () => isWorking() || creation.value !== null,
  isRestarting: isWorking,
  hasDrafts: () => hasDrafts.value,
  hasProblem: () =>
    failures.value.size > 0 || blocked.value !== null || creationFailure.value !== null,
  problemCount: () => starting.problemCount.value + failedCreations.value,
});
const { selected, page, select, openNew, goHome } = useSelection(servers);
const main = useTemplateRef("main");
async function showStart() {
  await nextTick();
  if (!main.value) return;
  main.value.scrollTop = 0;
  // The button that opened this page has gone, and a screen reader has to notice the change
  if (document.activeElement !== document.body) return;
  main.value.querySelector("h2")?.focus({ preventScroll: true });
}
watch([page, () => selected.value?.path], showStart);
const loading = ref(true);
/** Before that, nobody knows whether there is a folder. */
const hasSettings = ref(false);
const error = ref<string | null>(null);

async function dismiss(server: api.Server) {
  await api.forgetResult(server);
  refreshStates();
}

/** The app has their consoles, so they must stay in the list. */
const hasOwnServers = computed(() =>
  [...states.value.values()].some((state) => state.control === "console"),
);
/** The page or the core is about to start a server that closes now. */
const isRestarting = computed(
  () => isWaiting.value || [...states.value.values()].some((state) => state.willStart),
);
/** Until its first state arrives, a server can also be one of them. */
const isChecking = computed(() => servers.value.some(({ path }) => !states.value.has(path)));

const { status: update, failure: updateFailure, install: installUpdate } = useUpdate();
/** The app must close to install its new version, and something would stop or be lost. */
const cannotClose = computed(
  () =>
    hasOwnServers.value ||
    isRestarting.value ||
    busy.value ||
    creation.value !== null ||
    hasDrafts.value ||
    downloadedBytes.value !== null ||
    [...states.value.values()].some((state) => state.work),
);

/** Why the folder cannot change now, if it takes long. */
const folderNote = computed(() => {
  if (hasOwnServers.value) return t("stopToChangeFolder");
  return creation.value ? t("newServer.waitToChangeFolder") : undefined;
});
const newServerText = computed(() => {
  if (!creation.value) return t("newServer.open");
  const { done, size } = creation.value.arrived ?? { done: 0, size: 1 };
  return t("newServer.percent", { percent: Math.floor((done / size) * 100) });
});

/** The server that must close before the chosen one starts. */
const waitingFor = computed(() => {
  const other = selected.value && waiting.value.get(selected.value.path)?.other;
  return other === undefined ? null : nameOf(other);
});

const nameOf = (path: string) =>
  servers.value.find((server) => server.path === path)?.name ?? path;

type Failed = "error" | "settingsError" | "folders.error";
async function run(action: () => Promise<void>, failed: Failed = "error") {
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
let areSettingsRead = false;
async function readSettings() {
  const settings = await api.loadSettings();
  setPreferences(settings);
  setOrder(settings.panel);
  areSettingsRead = true;
  return settings;
}

async function changeFolder(ask: () => Promise<api.ChosenFolder | null>, failed?: Failed) {
  let hasChanged = false;
  await run(async () => {
    const chosen = await ask();
    if (!chosen) return;
    // The servers go in their groups. Without them, the app says it when the user moves something.
    if (!areSettingsRead) await readSettings().catch(() => undefined);
    servers.value = chosen.servers;
    folder.value = chosen.folder;
    hasChanged = true;
  }, failed);
  if (hasChanged) await showStart();
}

const chooseFolder = () => changeFolder(api.chooseFolder);
const createFolder = (place: api.FolderOffer["place"]) =>
  changeFolder(() => api.createServersFolder(place), "folders.error");

const { create: createServer } = useNewServer({
  servers,
  refresh,
  show: select,
  showForm: openNew,
  start: (server) => starting.start(server),
  // If the folder cannot be read, that explains it
  tellPlace: (path) => void (error.value ??= t("newServer.elsewhere", { path })),
});

/** The app closes, and nothing may start again. */
function stopAll() {
  starting.stopAllWaiting();
  void cancelNewServer();
}

async function startWanted() {
  if (!servers.value.length) return;
  await tryWantedStarts((path, request) => {
    const server = servers.value.find((one) => one.path === path);
    if (!server) return;
    select(server);
    void starting.start(server, request);
  });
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
  hasSettings.value = true;
  if (!folder.value) return;
  await refresh();
  await startWanted();
});
</script>

<template>
  <div class="surface flex h-screen flex-col">
    <TitleBar />
    <div class="flex min-h-0 flex-1">
      <SidePanel
        :servers="servers"
        :states="states"
        :failures="failures"
        :selected="selected"
        :is-home="servers.length > 0 && page === 'home'"
        @select="select"
        @home="goHome"
      >
        <template #create="{ isCollapsed }">
          <PanelButton
            v-if="folder"
            class="btn"
            :text="newServerText"
            :is-collapsed="isCollapsed"
            :aria-current="page === 'new' ? 'page' : undefined"
            @click="openNew"
          >
            <path
              d="M8 3v10M3 8h10"
              fill="none"
              class="stroke-brand"
              stroke-width="2"
              stroke-linecap="round"
            />
          </PanelButton>
        </template>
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
              :note="folderNote"
              :is-collapsed="isCollapsed"
              :disabled="loading || hasOwnServers || isRestarting || isChecking || creation !== null"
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
            <p v-if="folderNote && !isCollapsed" class="px-3 text-xs text-muted">
              {{ folderNote }}
            </p>
          </template>
          <AppSettings :is-collapsed="isCollapsed" :version="update?.current" />
        </template>
      </SidePanel>

      <main
        ref="main"
        class="min-w-0 flex-1 overflow-y-auto rounded-tl-3xl sheet border-t border-l border-line p-6 [scrollbar-gutter:stable]"
      >
        <p v-if="error" role="alert" class="mb-4 rounded-xl border border-warn p-4 text-warn">
          {{ error }}
        </p>
        <p v-if="orderFailure" role="alert" class="mb-4 rounded-xl border border-warn p-4 text-warn">
          {{ t("groups.notSaved") }}: {{ errorText(orderFailure) }}
        </p>
        <NewServer
          v-if="folder && page === 'new'"
          :key="folder"
          :folder="folder"
          @create="createServer"
        />
        <p v-else-if="loading && !servers.length && (folder || !hasSettings)" class="text-muted">
          {{ t("loading") }}
        </p>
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
          @create="openNew"
        />
        <FolderChoice
          v-else-if="!folder"
          :busy="loading"
          @choose="chooseFolder"
          @create="createFolder"
        />
        <section
          v-else-if="!error"
          class="mx-auto grid h-full max-w-md content-center justify-items-center gap-4 text-center"
        >
          <h2 class="text-2xl font-semibold" tabindex="-1">{{ t("emptyTitle") }}</h2>
          <p class="text-muted">{{ t("emptyText") }}</p>
          <div class="flex flex-wrap justify-center gap-2">
            <button type="button" class="btn btn-brand" @click="openNew">
              {{ t("newServer.open") }}
            </button>
            <button type="button" class="btn" @click="chooseFolder">{{ t("chooseFolder") }}</button>
          </div>
        </section>
      </main>
    </div>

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
      :is-restarting="isRestarting"
      :is-creating="creation !== null"
      @stop="stopAll"
    />
  </div>
</template>
