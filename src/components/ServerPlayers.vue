<script setup lang="ts">
import { computed, onMounted, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import * as api from "../api";
import { useErrorText } from "../errors";

const { server, state } = defineProps<{
  server: api.Server;
  state: api.ServerState | undefined;
}>();
const { t } = useI18n();
const errorText = useErrorText();
const id = useId();

/** The commands of the game for each list. */
const COMMANDS = {
  whitelist: { add: "whitelist add", remove: "whitelist remove" },
  operators: { add: "op", remove: "deop" },
  banned: { add: "ban", remove: "pardon" },
} as const;
type ListName = keyof typeof COMMANDS;
const LISTS: readonly ListName[] = ["whitelist", "operators", "banned"];

const lists = shallowRef<api.PlayerLists | null>(null);
const isWhitelistOn = shallowRef<boolean | null>(null);
const names = shallowRef<Record<ListName, string>>({ whitelist: "", operators: "", banned: "" });
const error = shallowRef<string | null>(null);
const isBusy = shallowRef(false);

const canChange = computed(() => state?.state === "running" && state.control !== "none");

async function load() {
  if (server.data === null) return;
  lists.value = await api.playerLists(server);
  const whitelist = (await api.gameOptions(server))["white-list"];
  isWhitelistOn.value = whitelist === undefined ? null : whitelist === "true";
}

async function run(action: () => Promise<void>) {
  error.value = null;
  isBusy.value = true;
  try {
    await action();
  } catch (reason) {
    error.value = errorText(reason);
  }
  isBusy.value = false;
}

/** The server writes its files a moment after the command. */
const send = (command: string) =>
  run(async () => {
    await api.sendCommand(server, command);
    await new Promise((resolve) => setTimeout(resolve, 1000));
    await load();
  });

async function add(list: ListName) {
  const name = names.value[list].trim();
  if (!name) return;
  await send(`${COMMANDS[list].add} ${name}`);
  if (error.value) return;
  const isThere = lists.value?.[list].some((other) => other.toLowerCase() === name.toLowerCase());
  if (isThere) names.value = { ...names.value, [list]: "" };
  else error.value = t("players.notAdded", { name });
}

onMounted(() => run(load));
// The server creates its files the first time that it starts
watch(
  () => state?.state,
  () => run(load),
);
</script>

<template>
  <section class="grid gap-5" :aria-label="t('tabs.players')">
    <p v-if="server.data === null" class="rounded-xl bg-raised p-4 text-muted">
      {{ t("players.unreachable") }}
    </p>
    <p v-if="error" role="alert" class="break-words text-warn select-text">{{ error }}</p>
    <p v-if="lists && !canChange" class="text-sm text-muted">
      {{ t(state?.state === "starting" ? "wait" : "players.startFirst") }}
    </p>

    <template v-if="lists">
      <div
        v-for="list in LISTS"
        :key="list"
        class="grid gap-3 rounded-xl bg-raised p-4"
        role="group"
        :aria-labelledby="`${id}-${list}`"
      >
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h3 :id="`${id}-${list}`" class="font-medium">{{ t(`players.${list}`) }}</h3>
            <p class="text-sm text-muted">{{ t(`players.${list}Text`) }}</p>
          </div>
          <button
            v-if="list === 'whitelist' && isWhitelistOn !== null"
            type="button"
            class="btn"
            :disabled="!canChange || isBusy"
            @click="send(isWhitelistOn ? 'whitelist off' : 'whitelist on')"
          >
            {{ t(isWhitelistOn ? "players.whitelistOff" : "players.whitelistOn") }}
          </button>
        </div>
        <p v-if="list === 'whitelist' && isWhitelistOn === false" class="text-sm text-warn">
          {{ t("players.whitelistIsOff") }}
        </p>
        <ul v-if="lists[list].length" class="flex flex-wrap gap-2">
          <li
            v-for="name in lists[list]"
            :key="name"
            class="flex items-center gap-2 rounded-lg bg-base py-1 pr-1 pl-3"
          >
            <span class="break-all">{{ name }}</span>
            <button
              type="button"
              class="grid size-7 place-items-center rounded-md text-muted hover:bg-line hover:text-text disabled:opacity-60"
              :disabled="!canChange || isBusy"
              :aria-label="t('players.remove', { name })"
              @click="send(`${COMMANDS[list].remove} ${name}`)"
            >
              <span aria-hidden="true">×</span>
            </button>
          </li>
        </ul>
        <p v-else class="text-sm text-muted">{{ t("players.empty") }}</p>
        <form v-if="canChange" class="flex flex-wrap gap-2" @submit.prevent="add(list)">
          <label :for="`${id}-${list}-name`" class="sr-only">{{ t("players.name") }}</label>
          <input
            :id="`${id}-${list}-name`"
            v-model="names[list]"
            type="text"
            class="field min-w-0 flex-1"
            autocomplete="off"
            spellcheck="false"
            maxlength="17"
            pattern="[.*]?[A-Za-z0-9_]{1,16}"
            :title="t('players.nameHelp')"
            :placeholder="t('players.name')"
          />
          <button type="submit" class="btn" :disabled="isBusy">{{ t("players.add") }}</button>
        </form>
      </div>
    </template>
  </section>
</template>
