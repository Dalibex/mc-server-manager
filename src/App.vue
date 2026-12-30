<script setup lang="ts">
import { computed, onMounted, ref, watch, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import * as api from "./api";
import { useErrorText } from "./errors";
import { setPreferences, useLook } from "./preferences";
import ServerDetails from "./components/ServerDetails.vue";
import ServerStatus from "./components/ServerStatus.vue";
import LeaveDialog from "./components/LeaveDialog.vue";
import AppSettings from "./components/AppSettings.vue";
import ServerIcon from "./components/ServerIcon.vue";
import RefreshButton from "./components/RefreshButton.vue";
import StartDialog from "./components/StartDialog.vue";
import { loadIcons } from "./serverIcons";
import { useStart } from "./useStart";
import { useStates } from "./useStates";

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
const { blocked, busy, waiting, failure } = starting;
watchEffect(() => (isWaiting.value = waiting.value.size > 0));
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

onMounted(() =>
  run(async () => {
    const settings = await api.loadSettings();
    folder.value = settings.serversFolder;
    setPreferences(settings);
    if (folder.value) servers.value = await api.listServers();
  }),
);
</script>

<template>
  <div class="grid h-screen grid-cols-[15rem_minmax(0,1fr)]">
    <aside class="flex min-h-0 flex-col gap-3 border-r border-line bg-panel p-3">
      <h1 class="px-2 pt-1 text-sm font-medium text-muted">{{ t("servers") }}</h1>
      <nav class="min-h-0 flex-1 space-y-1 overflow-y-auto">
        <button
          v-for="server in servers"
          :key="server.path"
          type="button"
          class="flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left transition-colors hover:bg-raised"
          :class="{ 'bg-raised': server === selected }"
          :aria-current="server === selected ? 'true' : undefined"
          @click="selectedPath = server.path"
        >
          <ServerIcon :server="server" class="size-8" />
          <span class="min-w-0">
            <span class="block truncate">{{ server.name }}</span>
            <span class="block truncate text-xs text-muted">
              <ServerStatus class="text-text" :status="states.get(server.path)" />
              · {{ t(`loader.${server.loader}`) }} {{ server.minecraftVersion }}
            </span>
          </span>
        </button>
      </nav>
      <div class="grid gap-2">
        <template v-if="folder">
          <RefreshButton :action="refreshAndTell" :disabled="loading" />
          <button
            type="button"
            class="btn"
            :disabled="loading || hasOwnServers"
            @click="chooseFolder"
          >
            {{ t("changeFolder") }}
          </button>
          <p v-if="hasOwnServers" class="px-2 text-xs text-muted">{{ t("stopToChangeFolder") }}</p>
        </template>
        <AppSettings />
      </div>
    </aside>

    <main class="min-w-0 overflow-y-auto p-6 [scrollbar-gutter:stable]">
      <p v-if="error" role="alert" class="mb-4 rounded-xl border border-warn p-4 text-warn">
        {{ t("error") }}: {{ error }}
      </p>
      <p v-if="loading && !servers.length" class="text-muted">{{ t("loading") }}</p>
      <ServerDetails
        v-else-if="selected"
        :server="selected"
        :state="states.get(selected.path)"
        :busy="busy"
        :failure="failure?.path === selected.path ? errorText(failure.error) : null"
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
      :server="blocked.server"
      :servers="servers"
      :problem="blocked.problem"
      @close="starting.cancel"
      @retry="starting.retry"
      @accept-eula="starting.acceptEulaAndStart"
      @stop-other="starting.stopOtherAndStart"
    />
    <LeaveDialog />
  </div>
</template>
