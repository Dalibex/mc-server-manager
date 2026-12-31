<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import * as api from "./api";
import { useErrorText } from "./errors";
import { setPreferences, useLook } from "./preferences";
import ServerDetails from "./components/ServerDetails.vue";
import LeaveDialog from "./components/LeaveDialog.vue";
import AppSettings from "./components/AppSettings.vue";
import SidePanel from "./components/SidePanel.vue";
import PanelButton from "./components/PanelButton.vue";
import RefreshButton from "./components/RefreshButton.vue";
import StartDialog from "./components/StartDialog.vue";
import { loadIcons } from "./serverIcons";
import { hasDrafts } from "./useGameOptions";
import { useStart } from "./useStart";
import { useStates } from "./useStates";
import { isWindowVisible } from "./windowVisible";

const { t } = useI18n();
const errorText = useErrorText();
useLook();
const folder = ref<string | null>(null);
const servers = ref<api.Server[]>([]);
/** The second half of a restart happens also while the window is minimized. */
const isWaiting = ref(false);
watch(servers, loadIcons);
const { states, refreshStates } = useStates(servers, isWaiting);
const starting = useStart({ servers, states, refresh: refreshStates });
const { blocked, busy, waiting, failures } = starting;
watchEffect(() => (isWaiting.value = waiting.value.size > 0));
// The window can close while the page has something that is not in the core
const isWorking = computed(() => isWaiting.value || busy.value);
const problems = computed(() => failures.value.size + (blocked.value ? 1 : 0));
async function tellTheApp() {
  // The window must be open before the app knows that the page has ended
  if (problems.value && !(await isWindowVisible())) await api.showWindow();
  await api.keepPage(hasDrafts.value || problems.value > 0, isWorking.value);
}
/** One at a time, because the last one to arrive counts. */
let telling = Promise.resolve();
watch(
  [isWorking, hasDrafts, problems],
  () => void (telling = telling.then(tellTheApp).catch(() => undefined)),
  { immediate: true },
);
const selectedPath = ref<string | null>(null);
const loading = ref(true);
const error = ref<string | null>(null);

const selected = computed(
  () =>
    servers.value.find((server) => server.path === selectedPath.value) ??
    servers.value[0],
);

async function dismiss(server: api.Server) {
  await api.forgetResult(server);
  refreshStates();
}

/** The app has their consoles, so they must stay in the list. */
const hasOwnServers = computed(() =>
  [...states.value.values()].some((state) => state.control === "console"),
);

/** The server that must close before the chosen one starts. */
const waitingFor = computed(() => {
  const other = selected.value && waiting.value.get(selected.value.path)?.other;
  return other === undefined ? null : nameOf(other);
});

const nameOf = (path: string) =>
  servers.value.find((server) => server.path === path)?.name ?? path;

async function run(action: () => Promise<void>) {
  loading.value = true;
  error.value = null;
  try {
    await action();
  } catch (reason) {
    error.value = errorText(reason);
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

const chooseFolder = () =>
  run(async () => {
    const chosen = await api.chooseFolder();
    if (!chosen) return;
    servers.value = chosen.servers;
    folder.value = chosen.folder;
  });

/** The user tried it from the hidden icon, and the app has a question about it. */
async function startWanted() {
  if (!servers.value.length) return;
  const wanted = await api.takeWantedStart().catch(() => null);
  const server = servers.value.find(({ path }) => path === wanted);
  if (!server) return;
  selectedPath.value = server.path;
  void starting.start(server);
}
const listening = [
  api.onStartWanted(() => void startWanted()),
  api.onPageCheck(() => void api.closingQuestionIsOpen()),
];
onUnmounted(async () => (await Promise.all(listening)).forEach((stop) => stop()));

onMounted(() =>
  run(async () => {
    const settings = await api.loadSettings();
    folder.value = settings.serversFolder;
    setPreferences(settings);
    if (folder.value) servers.value = await api.listServers();
    await startWanted();
  }),
);
</script>

<template>
  <div class="flex h-screen">
    <SidePanel
      :servers="servers"
      :states="states"
      :selected="selected"
      @select="selectedPath = $event.path"
    >
      <template #default="{ isCollapsed }">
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
            :disabled="loading || hasOwnServers || isWaiting"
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
        <AppSettings :is-collapsed="isCollapsed" />
      </template>
    </SidePanel>

    <main class="min-w-0 flex-1 overflow-y-auto p-6 [scrollbar-gutter:stable]">
      <p v-if="error" role="alert" class="mb-4 rounded-xl border border-warn p-4 text-warn">
        {{ t("error") }}: {{ error }}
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
