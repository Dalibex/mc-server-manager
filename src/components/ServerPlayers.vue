<script setup lang="ts">
import { computed, onMounted, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { knownPlayers, type KnownPlayer, type Server, type ServerState } from "../api";
import { useErrorText } from "../errors";
import { changeSkins } from "../faces";
import { isBefore } from "../gameVersions";
import { listPlayers, matches, type ListedPlayer, type OnlinePlayer } from "../players";
import { preferences } from "../preferences";
import { isPlayerName, usePlayerLists } from "../usePlayerLists";
import { usePlayHours } from "../usePlayHours";
import AppDialog from "./AppDialog.vue";
import PlayerRow from "./PlayerRow.vue";
import PlayerTimes from "./PlayerTimes.vue";
import PlayWeek from "./PlayWeek.vue";

const { server, state, online, onlineCount } = defineProps<{
  server: Server;
  state: ServerState | undefined;
  /** The connected players whose name the app knows. */
  online: readonly OnlinePlayer[];
  /** How many there are, if the server tells it. */
  onlineCount: number | null;
}>();
const { t, d } = useI18n();
const errorText = useErrorText();
const id = useId();
const { lists, error, isBusy, canChange, has, add, remove, send } = usePlayerLists(
  () => server,
  () => state,
);

/** The rows that the list adds each time, because each one asks for a skin. */
const PAGE = 30;
const limit = shallowRef(PAGE);
const search = shallowRef("");
const known = shallowRef<readonly KnownPlayer[]>([]);
const loadError = shallowRef<string | null>(null);

async function load() {
  if (server.data === null) return;
  loadError.value = null;
  try {
    known.value = await knownPlayers(server);
  } catch (reason) {
    loadError.value = errorText(reason);
  }
}
onMounted(load);

const onlineNames = () => online.map(({ name }) => name);
// The server remembers a player when they join, and writes the time when they leave. The game changes
// the order of the names all the time.
watch(() => onlineNames().sort().join(), load);
const { hours, times, timesError } = usePlayHours(
  () => server,
  () => {
    // It has written the times of all of them
    if (state?.state === "stopped") return { names: [], count: 0 };
    return onlineCount === null ? null : { names: onlineNames(), count: onlineCount };
  },
);

const players = computed(() => listPlayers(online, known.value));
const found = computed(() => players.value.filter((player) => matches(player, search.value)));
const connected = computed(() => found.value.filter(({ isOnline }) => isOnline));
const before = computed(() => found.value.filter(({ isOnline }) => !isOnline));
const namedCount = computed(() => players.value.filter(({ isOnline }) => isOnline).length);
const hidden = computed(() => Math.max(0, (onlineCount ?? 0) - namedCount.value));

function detailOf({ isOnline, lastSeen }: ListedPlayer) {
  if (isOnline) return t("players.connected");
  return lastSeen === null
    ? t("players.neverJoined")
    : t("players.lastSeen", { date: d(lastSeen * 1000, "long") });
}

const badgesOf = ({ name }: ListedPlayer) => [
  ...(has("operators", name) ? [t("players.operator")] : []),
  ...(has("banned", name) ? [t("players.banned")] : []),
  ...(has("whitelist", name) ? [t("players.whitelisted")] : []),
];

type Asked = "kick" | "ban" | "op";
/** What the user has to confirm. */
const asked = shallowRef<{ action: Asked; name: string } | null>(null);

function confirm() {
  if (!asked.value) return;
  const { action, name } = asked.value;
  asked.value = null;
  if (action === "kick") void send(`kick ${name}`);
  else void add(action === "ban" ? "banned" : "operators", name);
}

interface Action {
  /** It stays when the text changes, so the button keeps the focus. */
  key: string;
  text: string;
  run: () => unknown;
}

function actionsOf({ name, isOnline }: ListedPlayer): Action[] {
  // The name becomes part of a command
  if (!canChange.value || !isPlayerName(name)) return [];
  const ask = (action: Asked) => () => (asked.value = { action, name });
  const kick = { key: "kick", text: t("players.kick"), run: ask("kick") };
  const pairs = [
    {
      key: "ban",
      list: "banned",
      on: { text: t("players.ban"), run: ask("ban") },
      off: { text: t("players.pardon"), run: () => remove("banned", name) },
    },
    {
      key: "op",
      list: "operators",
      on: { text: t("players.op"), run: ask("op") },
      off: { text: t("players.deop"), run: () => remove("operators", name) },
    },
    {
      key: "whitelist",
      list: "whitelist",
      on: { text: t("players.allow"), run: () => add("whitelist", name) },
      off: { text: t("players.disallow"), run: () => remove("whitelist", name) },
    },
  ] as const;
  return [
    ...(isOnline ? [kick] : []),
    ...pairs.flatMap(({ key, list, on, off }) => {
      if (lists.value) return [{ key, ...(has(list, name) ? off : on) }];
      // Without the files of the server, the app does not know which one applies
      return [
        { key, ...on },
        { key: `${key}-off`, ...off },
      ];
    }),
  ];
}

/** The buttons stay enabled while a command runs, because a disabled one loses the focus. */
function runAction(action: Action) {
  if (!isBusy.value) action.run();
}

const groups = computed(() => {
  const isSearching = search.value.trim() !== "";
  const now = {
    name: "online",
    players: connected.value,
    count: isSearching ? connected.value.length : (onlineCount ?? namedCount.value),
    rest: 0,
  };
  const others = {
    name: "before",
    players: before.value.slice(0, limit.value),
    count: before.value.length,
    rest: Math.max(0, before.value.length - limit.value),
  };
  // The files are in a volume of Docker
  return server.data === null ? [now] : [now, others];
});

function emptyText(group: string) {
  if (search.value.trim()) return t("players.noMatch");
  if (group === "before") return t("players.noneBefore");
  if (state?.state !== "running") return t("players.off");
  if (onlineCount === null) return t("players.notTold");
  // The line below says how many there are
  return onlineCount ? "" : t("players.nobody");
}

const skinsError = shallowRef<string | null>(null);
async function switchSkins(event: Event) {
  if (!(event.target instanceof HTMLInputElement)) return;
  const box = event.target;
  skinsError.value = null;
  try {
    await changeSkins(box.checked);
  } catch (reason) {
    box.checked = preferences.value.showSkins;
    skinsError.value = errorText(reason);
  }
}
</script>

<template>
  <section class="grid gap-5" :aria-label="t('tabs.players')">
    <p v-if="server.data === null" class="rounded-xl bg-raised p-4 text-muted">
      {{ t("players.unreachable") }}
    </p>
    <p v-if="error ?? loadError" role="alert" class="break-words text-warn select-text">
      {{ error ?? loadError }}
    </p>

    <input
      v-model="search"
      type="search"
      class="field"
      autocomplete="off"
      spellcheck="false"
      :aria-label="t('players.search')"
      :placeholder="t('players.search')"
    />
    <p v-if="!canChange" class="text-sm text-muted">
      {{ t(state?.state === "starting" ? "wait" : "players.startFirst") }}
    </p>

    <section
      v-for="group in groups"
      :key="group.name"
      class="grid gap-2"
      :aria-labelledby="`${id}-${group.name}`"
    >
      <h3 :id="`${id}-${group.name}`" class="font-medium">
        {{ t(`players.${group.name}`) }}
        <span class="ml-1 text-sm font-normal text-muted tabular-nums">
          {{ group.count }}
        </span>
      </h3>
      <TransitionGroup v-if="group.players.length" name="list" tag="ul" class="relative grid gap-2">
        <PlayerRow
          v-for="player in group.players"
          :key="player.name"
          :name="player.name"
          :uuid="player.uuid"
          :detail="detailOf(player)"
          :is-online="player.isOnline"
          :badges="badgesOf(player)"
        >
          <div
            v-if="canChange"
            class="flex flex-wrap gap-1.5"
            role="group"
            :aria-label="t('players.actions', { name: player.name })"
          >
            <button
              v-for="action in actionsOf(player)"
              :key="action.key"
              type="button"
              class="chip aria-disabled:opacity-60"
              :aria-disabled="isBusy"
              @click="runAction(action)"
            >
              {{ action.text }}
            </button>
          </div>
        </PlayerRow>
      </TransitionGroup>
      <p v-else-if="emptyText(group.name)" class="text-sm text-muted">{{ emptyText(group.name) }}</p>
      <p v-if="group.name === 'online' && hidden" class="text-sm text-muted">
        {{ t("players.hidden", hidden) }}
      </p>
      <button
        v-if="group.rest"
        type="button"
        class="btn justify-self-start text-sm"
        @click="limit += PAGE"
      >
        {{ t("players.more", { count: Math.min(PAGE, group.rest) }) }}
      </button>
    </section>

    <div class="flex items-start gap-3 rounded-xl bg-raised p-4">
      <input
        :id="`${id}-skins`"
        type="checkbox"
        class="mt-1 size-4"
        :checked="preferences.showSkins"
        :aria-describedby="`${id}-skins-text`"
        @change="switchSkins"
      />
      <div>
        <label :for="`${id}-skins`">{{ t("players.showSkins") }}</label>
        <p :id="`${id}-skins-text`" class="text-sm text-muted">{{ t("players.showSkinsText") }}</p>
        <p v-if="skinsError" role="alert" class="text-sm text-warn">{{ skinsError }}</p>
      </div>
    </div>

    <PlayWeek v-if="hours" :hours="hours" />
    <!-- Before 1.7, the game does not note them -->
    <PlayerTimes
      v-if="times && (times.length || !isBefore(server.minecraftVersion, 7))"
      :times="times"
      :online="online"
    />
    <p v-if="timesError" role="alert" class="break-words text-warn select-text">
      {{ errorText(timesError) }}
    </p>

    <AppDialog
      v-if="asked"
      :title="t(`players.${asked.action}Title`, { name: asked.name })"
      @close="asked = null"
    >
      <p>{{ t(`players.${asked.action}Text`) }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="asked = null">{{ t("cancel") }}</button>
        <button
          type="button"
          class="btn"
          :class="{ 'text-danger': asked.action !== 'op' }"
          @click="confirm"
        >
          {{ t(`players.${asked.action}`) }}
        </button>
      </template>
    </AppDialog>
  </section>
</template>
