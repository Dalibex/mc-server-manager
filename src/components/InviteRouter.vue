<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { I18nT, useI18n } from "vue-i18n";
import { openRouter, type Invitation, type Server } from "../api";
import { useErrorText } from "../errors";
import { addPortText } from "../useInvite";

/** How to open the port in the router, one card for each step. */
const { server, addresses } = defineProps<{ server: Server; addresses: Invitation | null }>();
const { t } = useI18n();
const errorText = useErrorText();

const home = computed(() => addresses?.homes[0]);
/** The router needs the address of this computer in the home, and not the public one. */
const add = computed(() => {
  const port = addresses?.port;
  const computer = home.value?.computer;
  return t(addPortText(port, computer), { port, computer });
});

const error = shallowRef<string | null>(null);
async function open() {
  error.value = null;
  try {
    await openRouter(server);
  } catch (reason) {
    error.value = errorText(reason);
  }
}
</script>

<template>
  <ol class="grid gap-3 @2xl:grid-cols-2" role="list">
    <li class="flex gap-3 rounded-lg border border-line p-3">
      <span
        class="grid size-6 shrink-0 place-items-center rounded-full bg-line text-sm font-medium"
        aria-hidden="true"
      >
        1
      </span>
      <div class="min-w-0 flex-1 wrap-anywhere">
        <I18nT v-if="home" keypath="invite.router.enter" tag="p" scope="global">
          <template #router>
            <button
              type="button"
              class="rounded font-medium underline underline-offset-2 hover:text-brand"
              @click="open"
            >
              {{ home.router }}
            </button>
          </template>
        </I18nT>
        <p v-else>{{ t("invite.router.enterUsual") }}</p>
        <p v-if="error" role="alert" class="text-sm text-warn select-text">{{ error }}</p>
      </div>
    </li>
    <li class="flex gap-3 rounded-lg border border-line p-3">
      <span
        class="grid size-6 shrink-0 place-items-center rounded-full bg-line text-sm font-medium"
        aria-hidden="true"
      >
        2
      </span>
      <p class="min-w-0 flex-1 wrap-anywhere select-text">{{ add }}</p>
    </li>
  </ol>
</template>
