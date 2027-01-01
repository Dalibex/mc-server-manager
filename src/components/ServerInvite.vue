<script setup lang="ts">
import { computed, nextTick, onScopeDispose, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { openLink, type Server, type ServerState } from "../api";
import { useErrorText } from "../errors";
import { OUTSIDE_TEXTS, useInvite } from "../useInvite";
import CopyAddress from "./CopyAddress.vue";
import InviteDangers from "./InviteDangers.vue";
import InviteRouter from "./InviteRouter.vue";

/** The three ways to play with friends, each one with the address to give them. */
const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const emit = defineEmits<{
  /** The user wants to change who can join. */
  go: [tab: "access" | "settings"];
}>();
const { t } = useI18n();
const errorText = useErrorText();
const id = useId();
const {
  addresses,
  error,
  isLoading,
  read,
  shown,
  reachText,
  step,
  canBeOld,
  hasResult,
  publicAddress,
  isIpv6,
  canCheck,
  failure,
  check,
  dangers,
} = useInvite(
  () => server,
  () => state,
);

// The user comes back from installing Hamachi, or from connecting the cable
const readAgain = () => void read();
window.addEventListener("focus", readAgain);
onScopeDispose(() => window.removeEventListener("focus", readAgain));

/** Why there are not all the addresses, and how to have them. */
const reach = computed(() => {
  if (!reachText.value) return null;
  const why = t(reachText.value, { only: addresses.value?.only });
  const option = t("game.options.server-ip");
  const isDocker = server.runtime === "docker";
  return `${why} ${t(isDocker ? "invite.reach.fixDocker" : "invite.reach.fixNative", { option })}`;
});

const homes = computed(() => addresses.value?.homes ?? []);
/** They are for IPv4. */
const hasSteps = computed(() => shown.value.includes("router") && !isIpv6.value);

const outsideText = computed(() =>
  t(OUTSIDE_TEXTS[step.value], {
    option: t("game.options.enable-status"),
    only: addresses.value?.only,
  }),
);
const outsideColor = computed(() => {
  if (step.value === "answers") return "text-text";
  return canBeOld.value ? "text-warn" : "text-muted";
});

const linkError = shallowRef<string | null>(null);
async function openHamachi() {
  linkError.value = null;
  try {
    await openLink("hamachi");
  } catch (reason) {
    linkError.value = errorText(reason);
  }
}
const hamachi = useTemplateRef("hamachi");
/** The address and the link take the place of each other, and the one that goes can have the focus. */
watch(
  () => addresses.value?.hamachi,
  async () => {
    linkError.value = null;
    if (!hamachi.value?.contains(document.activeElement)) return;
    await nextTick();
    hamachi.value?.querySelector("button")?.focus({ preventScroll: true });
  },
);
</script>

<template>
  <div class="@container grid gap-5">
    <p v-if="error" role="alert" class="wrap-anywhere text-warn select-text">
      {{ t("invite.error") }}: {{ error }}
    </p>
    <p v-if="reach" class="wrap-anywhere text-warn select-text">{{ reach }}</p>
    <p v-if="shown.length && addresses?.port === null" class="text-warn">
      {{ t("invite.unknownPort") }}
    </p>

    <p v-if="isLoading" class="rounded-xl bg-raised p-4 text-muted">{{ t("invite.loading") }}</p>
    <template v-else>
      <div
        v-if="shown.includes('home') || shown.includes('hamachi')"
        class="grid gap-5"
        :class="{ '@2xl:grid-cols-2': shown.includes('home') && shown.includes('hamachi') }"
      >
        <section
          v-if="shown.includes('home')"
          class="flex flex-col gap-3 rounded-xl bg-raised p-4"
          :aria-labelledby="`${id}-home`"
        >
          <h3 :id="`${id}-home`" class="font-medium">{{ t("invite.home.title") }}</h3>
          <div v-for="home in homes" :key="home.computer" class="grid gap-1">
            <p v-if="homes.length > 1" class="text-sm font-medium wrap-anywhere">{{ home.name }}</p>
            <CopyAddress :address="home.address" />
          </div>
          <p v-if="!homes.length" class="text-sm text-warn">{{ t("invite.home.none") }}</p>
        </section>
        <section
          v-if="shown.includes('hamachi')"
          ref="hamachi"
          class="flex flex-col gap-3 rounded-xl bg-raised p-4"
          :aria-labelledby="`${id}-hamachi`"
        >
          <div>
            <h3 :id="`${id}-hamachi`" class="font-medium">{{ t("invite.hamachi.title") }}</h3>
            <p v-if="!addresses?.hamachi" class="text-sm text-muted">
              {{ t("invite.hamachi.install") }}
            </p>
          </div>
          <CopyAddress v-if="addresses?.hamachi" :address="addresses.hamachi" />
          <button v-else type="button" class="btn self-start" @click="openHamachi">
            {{ t("invite.hamachi.open") }}
          </button>
          <p v-if="linkError" role="alert" class="text-sm wrap-anywhere text-warn select-text">
            {{ linkError }}
          </p>
        </section>
      </div>

      <section
        v-if="shown.includes('outside')"
        class="grid gap-4 rounded-xl bg-raised p-4"
        :aria-labelledby="`${id}-outside`"
      >
        <h3 :id="`${id}-outside`" class="font-medium">
          {{ t(hasSteps ? "invite.router.title" : "invite.outside.title") }}
        </h3>
        <InviteRouter v-if="hasSteps" :server="server" :addresses="addresses" />
        <div class="flex flex-wrap items-center gap-x-4 gap-y-3">
          <!-- It stays there also when it cannot do anything, because the focus would be lost -->
          <button
            type="button"
            class="btn"
            :aria-disabled="!canCheck"
            :aria-describedby="addresses?.vpn ? `${id}-step ${id}-vpn` : `${id}-step`"
            @click="check"
          >
            {{ t(hasResult ? "invite.outside.again" : "invite.outside.check") }}
          </button>
          <div class="grid min-w-0 flex-1 basis-72 gap-1 text-sm">
            <p :id="`${id}-step`" role="status" :class="outsideColor">{{ outsideText }}</p>
            <p v-if="canBeOld" class="text-muted">{{ t("invite.outside.oldNote") }}</p>
            <p v-if="addresses?.vpn" :id="`${id}-vpn`" class="text-warn">{{ t("invite.vpn") }}</p>
          </div>
        </div>
        <p v-if="failure" role="alert" class="text-sm wrap-anywhere text-warn select-text">
          {{ failure }}
        </p>
        <div v-if="publicAddress" class="grid gap-1">
          <CopyAddress :address="publicAddress" />
          <p v-if="isIpv6" class="text-sm text-warn">{{ t("invite.outside.ipv6") }}</p>
        </div>
        <InviteDangers
          v-if="dangers.length"
          class="border-t border-line pt-4"
          :dangers="dangers"
          @go="(tab) => emit('go', tab)"
        />
      </section>
      <!-- Nobody knows who can reach that address -->
      <InviteDangers
        v-else-if="addresses?.reach === 'other' && dangers.length"
        class="rounded-xl bg-raised p-4"
        :dangers="dangers"
        @go="(tab) => emit('go', tab)"
      />
    </template>
  </div>
</template>
