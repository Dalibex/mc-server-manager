<script setup lang="ts">
import { computed, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import { useErrorText } from "../errors";
import type { UsageHistory } from "../usage";
import { useOnlinePlayers } from "../useOnlinePlayers";
import GameOptions from "./GameOptions.vue";
import LaunchSettings from "./LaunchSettings.vue";
import ServerAccess from "./ServerAccess.vue";
import ServerBackups from "./ServerBackups.vue";
import ServerConsole from "./ServerConsole.vue";
import ServerControls from "./ServerControls.vue";
import ServerPlayers from "./ServerPlayers.vue";
import ServerStatus from "./ServerStatus.vue";
import ServerUsage from "./ServerUsage.vue";
import ServerWork from "./ServerWork.vue";
import TabList from "./TabList.vue";

const { server, state, busy } = defineProps<{
  server: Server;
  state: ServerState | undefined;
  /** What it has used of the computer since it started. */
  history: UsageHistory | undefined;
  /** An action of the user is in progress. */
  busy: boolean;
  /** Why the last action of the user failed. */
  failure: string | null;
  /** The server that must close before this one starts. */
  waitingFor: string | null;
}>();
const emit = defineEmits<{
  start: [];
  stop: [];
  restart: [];
  kill: [];
  cancel: [];
  /** Something changed, and the state must arrive now. */
  changed: [];
  /** The files of the server changed. */
  rescan: [];
  dismiss: [];
}>();
const { t } = useI18n();

const errorText = useErrorText();
const id = useId();
const TABS = ["summary", "console", "players", "access", "backups", "settings"] as const;
/** It stays when the user chooses another server. */
const tab = shallowRef<(typeof TABS)[number]>("summary");
const tabTexts = computed(() => ({
  summary: t("tabs.summary"),
  console: t("tabs.console"),
  players: t("tabs.players"),
  access: t("tabs.access"),
  backups: t("tabs.backups"),
  settings: t("tabs.settings"),
}));

const facts = computed(() => [
  { label: t("type"), value: t(`loader.${server.loader}`) },
  { label: t("version"), value: server.minecraftVersion ?? t("unknown") },
  { label: t("runtime.label"), value: t(`runtime.${server.runtime}`) },
]);
const { online, count: onlineCount } = useOnlinePlayers(
  () => server,
  () => state,
);
const onlineNames = computed(() => online.value.map(({ name }) => name).join(", "));

const port = computed(() => state?.port ?? server.port);
const isOff = computed(() => state?.state === "stopped");
const reason = computed(() => (state && "reason" in state ? state.reason : null));
const lastLines = computed(() =>
  reason.value?.code === "closed" ? reason.value.detail : errorText(state?.error ?? ""),
);
const reasonText = computed(() => {
  if (!reason.value) return null;
  return reason.value.code === "other" ? reason.value.detail : t(`reason.${reason.value.code}`);
});
</script>

<template>
  <article class="flex min-h-full flex-col gap-5">
    <header class="grid gap-3">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="min-w-0">
          <h2 class="text-2xl font-semibold break-words">{{ server.name }}</h2>
          <p class="text-muted">
            <ServerStatus role="status" class="font-medium text-text" :status="state" />
            <template v-if="port"> · {{ t("port", { port }) }}</template>
          </p>
        </div>
        <ServerControls
          v-if="state"
          :state="state"
          :names="onlineNames"
          :busy="busy || waitingFor !== null"
          @start="emit('start')"
          @stop="emit('stop')"
          @restart="emit('restart')"
          @kill="emit('kill')"
        />
      </div>
      <p v-if="waitingFor" role="status" class="flex flex-wrap items-center gap-3 text-muted">
        {{
          waitingFor === server.name ? t("restarting") : t("waitingFor", { name: waitingFor })
        }}
        <button type="button" class="btn" @click="emit('cancel')">{{ t("cancel") }}</button>
      </p>
      <p v-if="failure" role="alert" class="break-words text-warn select-text">
        {{ t("actionFailed") }}: {{ failure }}
      </p>
      <p v-if="state?.error" role="alert" class="text-warn">{{ t("dockerError") }}</p>
      <p v-if="reasonText" class="break-words text-muted select-text">{{ reasonText }}</p>
      <pre
        v-if="lastLines"
        class="max-h-60 overflow-auto rounded-xl bg-panel p-4 text-xs whitespace-pre-wrap break-words select-text"
        tabindex="0"
        >{{ lastLines }}</pre
      >
    </header>
    <ServerWork v-if="state" :state="state" @dismiss="emit('dismiss')" />
    <TabList :id="id" v-model="tab" :names="TABS" :texts="tabTexts" :label="t('tabs.label')" />
    <div
      :id="`${id}-panel`"
      role="tabpanel"
      :aria-labelledby="`${id}-${tab}`"
      class="flex flex-1 flex-col gap-5"
    >
      <ServerConsole
        v-if="tab === 'console'"
        :key="`console-${server.path}`"
        :server="server"
        :state="state"
      />
      <ServerPlayers
        v-else-if="tab === 'players'"
        :key="`players-${server.path}`"
        :server="server"
        :state="state"
        :online="online"
        :online-count="onlineCount"
      />
      <ServerAccess
        v-else-if="tab === 'access'"
        :key="`access-${server.path}`"
        :server="server"
        :state="state"
      />
      <ServerBackups
        v-else-if="tab === 'backups'"
        :key="`backups-${server.path}`"
        :server="server"
        :state="state"
        @changed="emit('changed')"
      />
      <template v-else-if="tab === 'settings'">
        <LaunchSettings
          v-if="server.runtime === 'native'"
          :key="`launch-${server.path}`"
          :server="server"
          :is-on="!isOff"
        />
        <GameOptions
          v-if="server.data !== null"
          :key="`game-${server.path}`"
          :server="server"
          :state="state"
          @changed="emit('rescan')"
        />
      </template>
      <template v-else>
        <p v-if="server.problem" class="rounded-xl border border-warn p-4 text-warn">
          {{ t("problem") }}: {{ server.problem }}
        </p>
        <ServerUsage
          v-if="state?.state === 'running'"
          :key="`usage-${server.path}`"
          :state="state"
          :names="onlineNames"
          :history="history"
        />
        <dl class="grid gap-3 sm:grid-cols-3">
          <div v-for="fact in facts" :key="fact.label" class="rounded-xl bg-raised p-4">
            <dt class="text-sm text-muted">{{ fact.label }}</dt>
            <dd class="text-lg font-medium">{{ fact.value }}</dd>
          </div>
        </dl>
        <div class="rounded-xl bg-raised p-4">
          <p class="text-sm text-muted">{{ t("location") }}</p>
          <p class="font-mono text-sm break-all select-text">{{ server.path }}</p>
        </div>
      </template>
    </div>
  </article>
</template>
