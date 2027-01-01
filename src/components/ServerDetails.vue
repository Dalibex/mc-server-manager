<script setup lang="ts">
import { computed, nextTick, onScopeDispose, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, type Server, type ServerState } from "../api";
import { useErrorText } from "../errors";
import { durationText, type Range } from "../usage";
import { useOnlinePlayers } from "../useOnlinePlayers";
import { useReasonText } from "../useReasonText";
import { useWorldTimes } from "../useWorldTimes";
import BannerButton from "./BannerButton.vue";
import BannerDialog from "./BannerDialog.vue";
import ComposeOptions from "./ComposeOptions.vue";
import GameOptions from "./GameOptions.vue";
import IconDialog from "./IconDialog.vue";
import LaunchSettings from "./LaunchSettings.vue";
import LoaderIcon from "./LoaderIcon.vue";
import ServerAccess from "./ServerAccess.vue";
import ServerBackups from "./ServerBackups.vue";
import ServerBanner from "./ServerBanner.vue";
import ServerConsole from "./ServerConsole.vue";
import ServerControls from "./ServerControls.vue";
import ServerCrash from "./ServerCrash.vue";
import ServerFolder from "./ServerFolder.vue";
import ServerHealth from "./ServerHealth.vue";
import ServerIcon from "./ServerIcon.vue";
import ServerInvite from "./ServerInvite.vue";
import ServerPlayers from "./ServerPlayers.vue";
import ServerStatus from "./ServerStatus.vue";
import ServerTasks from "./ServerTasks.vue";
import ServerUsage from "./ServerUsage.vue";
import ServerWork from "./ServerWork.vue";
import TabList from "./TabList.vue";

const { server, state, busy, waitingFor } = defineProps<{
  server: Server;
  state: ServerState | undefined;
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
  /** The user has read why the last action failed. */
  forgetFailure: [];
}>();
/** The page to invite friends is on the screen, in the place of the rest. */
const isInviting = defineModel<boolean>("inviting", { required: true });
const { t, d } = useI18n();

const errorText = useErrorText();
const id = useId();
const TABS = [
  "summary",
  "console",
  "players",
  "access",
  "backups",
  "tasks",
  "settings",
] as const;
/** It stays when the user goes from one server to another. From the home page, each one opens with its
 * summary. */
const tab = shallowRef<(typeof TABS)[number]>("summary");
const range = shallowRef<Range>(10);
const isChoosingIcon = shallowRef(false);
const isChoosingBanner = shallowRef(false);
const tabTexts = computed(() => ({
  summary: t("tabs.summary"),
  console: t("tabs.console"),
  players: t("tabs.players"),
  access: t("tabs.access"),
  backups: t("tabs.backups"),
  tasks: t("tabs.tasks"),
  settings: t("tabs.settings"),
}));

/** The button that asks for it disappears, so the focus goes to the tab. */
async function openBackups() {
  tab.value = "backups";
  await nextTick();
  document.getElementById(`${id}-backups`)?.focus();
}

/** Why the buttons wait: this page or the core is about to start the server. */
const waitText = computed(() => {
  if (waitingFor && waitingFor !== server.name) return t("waitingFor", { name: waitingFor });
  if (!waitingFor && !state?.willStart) return null;
  return t(state && looksClosed(state) ? "startingAgain" : "restarting");
});

const facts = computed(() => [
  { label: t("type"), value: t(`loader.${server.loader}`), loader: server.loader },
  { label: t("version"), value: server.minecraftVersion ?? t("unknown") },
  { label: t("runtime.label"), value: t(`runtime.${server.runtime}`) },
]);
/** The server is about to change its state, and the user waits for it. */
const isChanging = computed(() => state?.state === "starting" || state?.state === "stopping");

const { online, count: onlineCount } = useOnlinePlayers(
  () => server,
  () => state,
);
const onlineNames = computed(() => online.value.map(({ name }) => name).join(", "));

const now = shallowRef(Date.now());
const timer = setInterval(() => {
  if (!document.hidden) now.value = Date.now();
}, 1000);
onScopeDispose(() => clearInterval(timer));
const times = useWorldTimes(
  () => server,
  () => state,
  () => now.value,
);
const totalText = computed(() =>
  times.value ? durationText(times.value.total, (years) => t("times.years", years)) : null,
);

const heading = useTemplateRef("heading");
const controls = useTemplateRef("controls");
/** The button disappears with the failure, so the focus goes to what the user can do next. */
function forgetFailure() {
  emit("forgetFailure");
  controls.value?.focus();
}

function openAccess() {
  tab.value = "access";
  isInviting.value = false;
}

const port = computed(() => state?.port ?? server.port);
const isOff = computed(() => state?.state === "stopped");
const reason = computed(() => (state && "reason" in state ? state.reason : null));
/** The last lines of a server that closed by itself. */
const crashLines = computed(() => (reason.value?.code === "closed" ? reason.value.detail : null));
const isCrashOutOfSight = computed(() => crashLines.value !== null && tab.value !== "summary");
const dockerLines = computed(() => errorText(state?.error ?? ""));
const reasonOf = useReasonText();
const reasonText = computed(() => reasonOf(state));

const tabList = useTemplateRef("tabList");
/** The button that goes to another tab disappears with its own one, so the focus goes there too. */
async function goTo(name: (typeof TABS)[number]) {
  tab.value = name;
  await nextTick();
  tabList.value?.focus();
}
</script>

<template>
  <ServerInvite
    v-if="isInviting"
    :key="`invite-${server.path}`"
    :server="server"
    :state="state"
    @back="isInviting = false"
    @open-access="openAccess"
  />
  <article v-else class="flex min-h-full flex-col gap-5">
    <header class="grid grid-cols-[minmax(0,1fr)] gap-3">
      <!-- A narrow window needs the room for the name and the buttons -->
      <div class="@container overflow-hidden rounded-2xl bg-raised">
        <div class="flex">
          <div
            class="group/banner relative hidden min-h-32 w-64 shrink-0 @xl:block @4xl:min-h-40 @4xl:w-80"
          >
            <ServerBanner :server="server" class="absolute! inset-0" />
            <BannerButton
              :name="server.name"
              class="absolute top-2 left-2"
              @click="isChoosingBanner = true"
            />
          </div>
          <div class="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-3 p-4">
            <div class="flex min-w-0 items-center gap-4">
              <button
                type="button"
                class="group/icon relative grid size-14 shrink-0 place-items-center rounded-xl bg-line transition-colors not-disabled:hover:bg-line/70"
                :disabled="server.data === null"
                :aria-label="t('icon.change')"
                :title="server.data === null ? undefined : t('icon.change')"
                @click="isChoosingIcon = true"
              >
                <ServerIcon :server="server" class="size-10" :class="{ breathing: isChanging }" />
                <span
                  v-if="server.data !== null"
                  class="absolute -right-1.5 -bottom-1.5 grid size-6 place-items-center rounded-full border-2 border-raised bg-line text-muted transition-colors group-hover/icon:text-text"
                  aria-hidden="true"
                >
                  <svg viewBox="0 0 16 16" class="size-3">
                    <path
                      d="M2.500 13.500 3.200 10.500 10.800 2.900 13.100 5.200 5.500 12.800Z"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="1.800"
                      stroke-linejoin="round"
                    />
                  </svg>
                </span>
              </button>
              <div class="min-w-0">
                <h2 ref="heading" class="text-2xl font-semibold wrap-anywhere" tabindex="-1">
                  {{ server.name }}
                </h2>
                <p class="text-muted">
                  <ServerStatus role="status" class="font-medium text-text" :status="state" />
                  <template v-if="port"> · {{ t("port", { port }) }}</template>
                </p>
                <!-- `ServerCrash` says it too, also when the server wrote no log -->
                <p v-if="times?.closed && crashLines === null" class="text-sm text-muted">
                  {{ t("times.closed", { date: d(times.closed, "long") }) }}
                </p>
              </div>
            </div>
            <div class="flex flex-wrap items-center gap-2">
              <button type="button" class="btn btn-brand" @click="isInviting = true">
                {{ t("invite.action") }}
              </button>
              <ServerControls
                v-if="state"
                ref="controls"
                :key="server.path"
                :name="server.name"
                :state="state"
                :names="onlineNames"
                :busy="busy || waitText !== null"
                @start="emit('start')"
                @stop="emit('stop')"
                @restart="emit('restart')"
                @kill="emit('kill')"
              />
            </div>
          </div>
        </div>
      </div>
      <div class="busy-track" :class="{ 'is-busy': isChanging }" aria-hidden="true" />
      <p v-if="waitText" role="status" class="flex flex-wrap items-center gap-3 text-muted">
        <span class="min-w-0 wrap-anywhere">{{ waitText }}</span>
        <button type="button" class="btn" @click="emit('cancel')">{{ t("cancel") }}</button>
      </p>
      <div
        v-if="failure"
        role="alert"
        class="flex flex-wrap items-start justify-between gap-3 text-warn"
      >
        <p class="min-w-0 flex-1 wrap-anywhere select-text">{{ t("actionFailed") }}: {{ failure }}</p>
        <button type="button" class="btn text-text" @click="forgetFailure">
          {{ t("work.dismiss") }}
        </button>
      </div>
      <!-- A screen reader only notices a change inside a status that was already there. In the
           summary, `ServerCrash` is on the screen. -->
      <div :class="isCrashOutOfSight ? 'flex flex-wrap items-center gap-3 text-warn' : 'sr-only'">
        <p role="status" class="min-w-0">{{ crashLines === null ? "" : t("crash.closed") }}</p>
        <button
          v-if="isCrashOutOfSight"
          type="button"
          class="btn text-sm text-text"
          @click="goTo('summary')"
        >
          {{ t("crash.why") }}
        </button>
      </div>
      <p v-if="state?.error" role="alert" class="text-warn">{{ t("dockerError") }}</p>
      <p v-if="server.log4shell === 'open'" class="max-w-prose text-warn">
        {{ t("log4shell.open", { version: server.minecraftVersion }) }}
      </p>
      <p v-else-if="server.log4shell === 'unknown'" class="max-w-prose text-warn">
        {{ t("log4shell.unknown") }}
      </p>
      <p v-if="reasonText" class="break-words text-muted select-text">{{ reasonText }}</p>
      <pre
        v-if="dockerLines"
        class="always-dark max-h-60 overflow-auto rounded-xl bg-panel p-4 text-xs whitespace-pre-wrap break-words select-text"
        tabindex="0"
        >{{ dockerLines }}</pre
      >
    </header>
    <IconDialog
      v-if="isChoosingIcon"
      :key="`icon-${server.path}`"
      :server="server"
      :is-on="state !== undefined && !looksClosed(state)"
      @close="isChoosingIcon = false"
    />
    <BannerDialog
      v-if="isChoosingBanner"
      :key="`banner-${server.path}`"
      :server="server"
      @close="isChoosingBanner = false"
    />
    <ServerWork v-if="state" :key="`work-${server.path}`" :state="state" @dismiss="emit('dismiss')" />
    <TabList
      :id="id"
      ref="tabList"
      v-model="tab"
      :names="TABS"
      :texts="tabTexts"
      :label="t('tabs.label')"
    />
    <div
      :id="`${id}-panel`"
      :key="tab"
      role="tabpanel"
      :aria-labelledby="`${id}-${tab}`"
      class="appear flex flex-1 flex-col gap-5"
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
      <ServerTasks
        v-else-if="tab === 'tasks'"
        :key="`tasks-${server.path}`"
        :server="server"
        @open-backups="openBackups"
      />
      <template v-else-if="tab === 'settings'">
        <LaunchSettings
          v-if="server.runtime === 'native'"
          :key="`launch-${server.path}`"
          :server="server"
          :is-on="!isOff"
        />
        <ComposeOptions
          v-else
          :key="`compose-${server.path}`"
          :server="server"
          :state="state"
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
        <ServerCrash
          v-if="crashLines !== null"
          :key="`crash-${server.path}`"
          :server="server"
          :lines="crashLines"
          :busy="busy"
          :will-start="state?.willStart ?? false"
          @go="goTo"
        />
        <ServerHealth
          v-if="state"
          :key="`health-${server.path}`"
          :server="server"
          :state="state"
          :now="now"
          :closed="times?.closed ?? null"
          :has-failed="failure !== null"
          :has-world="times !== null"
          @changed="emit('changed')"
          @gone="heading?.focus({ preventScroll: true })"
          @go="goTo"
        />
        <ServerUsage
          :key="`usage-${server.path}`"
          v-model:range="range"
          :server="server"
          :state="state"
          :online="online"
          :online-count="onlineCount"
          :total="totalText"
        />
        <dl class="grid gap-3 sm:grid-cols-3">
          <div v-for="fact in facts" :key="fact.label" class="rounded-xl bg-raised p-4">
            <dt class="text-sm text-muted">{{ fact.label }}</dt>
            <dd class="flex items-center gap-2 text-lg font-medium">
              <LoaderIcon v-if="fact.loader" :loader="fact.loader" class="size-6" />
              {{ fact.value }}
            </dd>
          </div>
        </dl>
        <ServerFolder :key="`folder-${server.path}`" :server="server" />
      </template>
    </div>
  </article>
</template>
