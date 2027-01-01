<script setup lang="ts">
import { computed, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import { openFolder, removeServer, serverRemoval, type Removal, type Server } from "../api";
import { useErrorText, useWorkErrorText } from "../errors";
import { useGigabytes } from "../gigabytes";
import { forgetServer } from "../panelOrder";
import { changeOrder, savedOrder } from "../savedOrder";
import { forgetDrafts } from "../useGameOptions";
import AppDialog from "./AppDialog.vue";

/** Sends the server to the trash of the system, after the user has written its name. */
const { server, isOff } = defineProps<{ server: Server; isOff: boolean }>();
const emit = defineEmits<{ removed: [] }>();
const { t } = useI18n();
const errorText = useErrorText();
const workErrorText = useWorkErrorText();
const gigabytes = useGigabytes();
const id = useId();

const removal = shallowRef<Removal | null>(null);
const error = shallowRef<string | null>(null);
const isBusy = shallowRef(false);
const isAsking = shallowRef(false);
const written = shallowRef("");
/** The same letter can have two forms, and the keyboard gives only one. */
const isRight = computed(() => written.value.normalize() === server.name.normalize());

async function ask() {
  if (!isOff || isBusy.value) return;
  isBusy.value = true;
  error.value = null;
  try {
    removal.value = await serverRemoval(server);
    written.value = "";
    isAsking.value = true;
  } catch (reason) {
    error.value = errorText(reason);
  }
  isBusy.value = false;
}

async function remove() {
  if (!isRight.value || isBusy.value || !removal.value?.fits) return;
  isBusy.value = true;
  error.value = null;
  try {
    await removeServer(server, server.name);
    forgetDrafts(server);
    // Another server can have this name later, and it is a new one
    changeOrder(forgetServer(savedOrder.value, server.path));
    isAsking.value = false;
    emit("removed");
  } catch (reason) {
    error.value = workErrorText(reason);
  }
  isBusy.value = false;
}

async function open() {
  try {
    await openFolder(server);
  } catch (reason) {
    error.value = errorText(reason);
  }
}
</script>

<template>
  <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-raised p-4">
    <div class="min-w-0 flex-1">
      <h3 class="font-medium">{{ t("removal.title") }}</h3>
      <p :id="`${id}-why`" class="text-sm text-muted">
        {{ t(isOff ? "removal.text" : "removal.stopFirst") }}
      </p>
      <p v-if="error && !isAsking" role="alert" class="text-sm wrap-anywhere text-warn select-text">
        {{ error }}
      </p>
    </div>
    <button
      type="button"
      class="btn text-danger"
      :aria-disabled="!isOff || isBusy"
      :aria-describedby="`${id}-why`"
      @click="ask"
    >
      {{ t("removal.action") }}
    </button>
    <AppDialog
      v-if="isAsking && removal"
      :title="t('removal.question', { name: server.name })"
      :is-locked="isBusy"
      @close="isAsking = false"
    >
      <template v-if="removal.fits">
        <p :id="`${id}-what`">
          {{
            t(removal.keepsWorld ? "removal.whatIsLeft" : "removal.what", removal.backups, {
              named: { size: gigabytes(removal.bytes / 1024 ** 2), count: removal.backups },
            })
          }}
        </p>
        <p v-if="removal.keepsWorld">{{ t("removal.keepsWorld") }}</p>
        <form :id="`${id}-form`" class="grid gap-1" @submit.prevent="remove">
          <label :for="`${id}-name`">
            {{ t("removal.write") }}
            <strong class="whitespace-pre-wrap text-text select-text">{{ server.name }}</strong>
          </label>
          <input
            :id="`${id}-name`"
            v-model="written"
            type="text"
            class="field text-text"
            autocomplete="off"
            spellcheck="false"
            autofocus
            :aria-describedby="`${id}-what`"
          />
        </form>
      </template>
      <p v-else class="text-warn">{{ t("removal.noTrash") }}</p>
      <p v-if="error" role="alert" class="wrap-anywhere text-warn select-text">{{ error }}</p>
      <template #actions>
        <button type="button" class="btn" :disabled="isBusy" @click="isAsking = false">
          {{ t("cancel") }}
        </button>
        <button
          v-if="removal.fits"
          type="submit"
          class="btn text-danger"
          :form="`${id}-form`"
          :disabled="!isRight || isBusy"
        >
          {{ t(isBusy ? "removal.busy" : "removal.confirm") }}
        </button>
        <button v-else type="button" class="btn" @click="open">{{ t("openFolder") }}</button>
      </template>
    </AppDialog>
  </div>
</template>
