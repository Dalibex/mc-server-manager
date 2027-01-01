<script setup lang="ts">
import { computed, nextTick, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import {
  ACCOUNT_PATTERN,
  LISTS,
  NAME_PATTERN,
  usePlayerLists,
  type ListName,
} from "../usePlayerLists";

const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const { t } = useI18n();
const id = useId();
const {
  lists,
  isWhitelistOn,
  hasNoSwitch,
  checksAccounts,
  error,
  isBusy,
  isReloaded,
  canChange,
  isClosed,
  canEditFiles,
  canChangeList,
  add,
  remove,
  switchWhitelist,
  reloadWhitelist,
} = usePlayerLists(
  () => server,
  () => state,
);

const names = shallowRef<Record<ListName, string>>({ whitelist: "", operators: "", banned: "" });

const boxes = useTemplateRef("boxes");

/** What the user has to know before they add somebody to the whitelist. */
const hint = computed(() => {
  if (checksAccounts.value === null) return "";
  return t(checksAccounts.value ? "access.asksMojang" : "access.sameCapitals");
});
/** During a backup the box stays, but nobody can use it. */
const hasBox = (list: ListName) => canChangeList(list) || (list === "whitelist" && isClosed.value);

/** The button disappears with the name, so the focus goes to the box of the same list, unless the
 * user is already in another place. */
async function removeName(list: ListName, name: string) {
  await remove(list, name);
  await nextTick();
  if (document.activeElement !== document.body) return;
  boxes.value?.find((box) => box.dataset.list === list)?.focus();
}

/** The buttons stay enabled while a command runs, because a disabled one loses the focus. */
function pressSwitch() {
  if (!isBusy.value) void switchWhitelist();
}

function pressReload() {
  if (!isBusy.value) void reloadWhitelist();
}

async function addWritten(list: ListName) {
  if (isBusy.value) return;
  const name = names.value[list].trim();
  if (name && (await add(list, name))) names.value = { ...names.value, [list]: "" };
}
</script>

<template>
  <section class="grid gap-5" :aria-label="t('tabs.access')">
    <p v-if="server.data === null" class="rounded-xl bg-raised p-4 text-muted">
      {{ t("access.unreachable") }}
    </p>
    <p v-if="error" role="alert" class="break-words text-warn select-text">{{ error }}</p>
    <p v-if="lists && !canChange && !isClosed" class="text-sm text-muted">
      {{ t(state?.state === "starting" ? "wait" : "access.startFirst") }}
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
            <h3 :id="`${id}-${list}`" class="font-medium">{{ t(`access.${list}`) }}</h3>
            <p class="text-sm text-muted">{{ t(`access.${list}Text`) }}</p>
            <p v-if="list === 'whitelist'" role="status" class="text-sm text-muted">
              {{ isReloaded ? t("access.reloaded") : "" }}
            </p>
          </div>
          <div v-if="list === 'whitelist'" class="flex flex-wrap gap-2">
            <button
              v-if="canChange"
              type="button"
              class="btn"
              :aria-disabled="isBusy"
              @click="pressReload"
            >
              {{ t("access.reload") }}
            </button>
            <button
              v-if="isWhitelistOn !== null"
              type="button"
              class="btn"
              :disabled="!canChangeList(list)"
              :aria-disabled="isBusy"
              @click="pressSwitch"
            >
              {{ t(isWhitelistOn ? "access.whitelistOff" : "access.whitelistOn") }}
            </button>
          </div>
        </div>
        <p v-if="list === 'whitelist' && isWhitelistOn === false" class="text-sm text-warn">
          {{ t("access.whitelistIsOff") }}
        </p>
        <p v-if="list === 'whitelist' && isClosed && hasNoSwitch" class="text-sm text-warn">
          {{ t("access.whitelistNotYet") }}
        </p>
        <p
          v-if="list === 'whitelist' && isClosed && !canEditFiles"
          role="status"
          class="text-sm text-muted"
        >
          {{ t("game.waitForWork") }}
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
              :disabled="!canChangeList(list) || isBusy"
              :aria-label="t('access.remove', { name })"
              @click="removeName(list, name)"
            >
              <span aria-hidden="true">×</span>
            </button>
          </li>
        </ul>
        <p v-else class="text-sm text-muted">{{ t("access.empty") }}</p>
        <form
          v-if="hasBox(list)"
          class="flex flex-wrap gap-2"
          @submit.prevent="addWritten(list)"
        >
          <label :for="`${id}-${list}-name`" class="sr-only">{{ t("access.name") }}</label>
          <input
            :id="`${id}-${list}-name`"
            ref="boxes"
            v-model="names[list]"
            :data-list="list"
            type="text"
            class="field min-w-0 flex-1 disabled:opacity-60"
            autocomplete="off"
            spellcheck="false"
            maxlength="17"
            :disabled="!canChangeList(list)"
            :pattern="canChange ? NAME_PATTERN : ACCOUNT_PATTERN"
            :title="t('access.nameHelp')"
            :placeholder="t('access.name')"
            :aria-describedby="list === 'whitelist' && hint ? `${id}-hint` : undefined"
          />
          <button
            type="submit"
            class="btn"
            :disabled="!canChangeList(list)"
            :aria-disabled="isBusy"
          >
            {{ t("access.add") }}
          </button>
          <p
            v-if="list === 'whitelist' && hint"
            :id="`${id}-hint`"
            class="w-full text-sm text-muted"
          >
            {{ hint }}
          </p>
        </form>
        <p v-else-if="isClosed" class="text-sm text-muted">{{ t("access.startFirstList") }}</p>
      </div>
    </template>
  </section>
</template>
