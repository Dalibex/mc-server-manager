<script setup lang="ts">
import { nextTick, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import { LISTS, NAME_PATTERN, usePlayerLists, type ListName } from "../usePlayerLists";

const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const { t } = useI18n();
const id = useId();
const { lists, isWhitelistOn, error, isBusy, canChange, add, remove, send } = usePlayerLists(
  () => server,
  () => state,
);

const names = shallowRef<Record<ListName, string>>({ whitelist: "", operators: "", banned: "" });

const boxes = useTemplateRef("boxes");

/** The button disappears with the name, so the focus goes to the box of the same list, unless the
 * user is already in another place. */
async function removeName(list: ListName, name: string) {
  await remove(list, name);
  await nextTick();
  if (document.activeElement !== document.body) return;
  boxes.value?.find((box) => box.dataset.list === list)?.focus();
}

/** The button stays enabled while the command runs, because a disabled one loses the focus. */
function switchWhitelist() {
  if (!isBusy.value) void send(isWhitelistOn.value ? "whitelist off" : "whitelist on");
}

async function addWritten(list: ListName) {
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
    <p v-if="lists && !canChange" class="text-sm text-muted">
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
          </div>
          <button
            v-if="list === 'whitelist' && isWhitelistOn !== null"
            type="button"
            class="btn"
            :disabled="!canChange"
            :aria-disabled="isBusy"
            @click="switchWhitelist"
          >
            {{ t(isWhitelistOn ? "access.whitelistOff" : "access.whitelistOn") }}
          </button>
        </div>
        <p v-if="list === 'whitelist' && isWhitelistOn === false" class="text-sm text-warn">
          {{ t("access.whitelistIsOff") }}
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
              :aria-label="t('access.remove', { name })"
              @click="removeName(list, name)"
            >
              <span aria-hidden="true">×</span>
            </button>
          </li>
        </ul>
        <p v-else class="text-sm text-muted">{{ t("access.empty") }}</p>
        <form v-if="canChange" class="flex flex-wrap gap-2" @submit.prevent="addWritten(list)">
          <label :for="`${id}-${list}-name`" class="sr-only">{{ t("access.name") }}</label>
          <input
            :id="`${id}-${list}-name`"
            ref="boxes"
            v-model="names[list]"
            :data-list="list"
            type="text"
            class="field min-w-0 flex-1"
            autocomplete="off"
            spellcheck="false"
            maxlength="17"
            :pattern="NAME_PATTERN"
            :title="t('access.nameHelp')"
            :placeholder="t('access.name')"
          />
          <button type="submit" class="btn" :disabled="isBusy">{{ t("access.add") }}</button>
        </form>
      </div>
    </template>
  </section>
</template>
