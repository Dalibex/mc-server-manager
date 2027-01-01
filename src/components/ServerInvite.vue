<script setup lang="ts">
import { computed, onScopeDispose, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import { openLink, type Server, type ServerState } from "../api";
import { useErrorText } from "../errors";
import { ACCESS_TEXTS, addPortText, OUTSIDE_TEXTS, useInvite } from "../useInvite";
import CopyAddress from "./CopyAddress.vue";
import InviteSteps from "./InviteSteps.vue";
import ServerStatus from "./ServerStatus.vue";

/** Which address the friends need, whether it works from outside, and how to make it work. */
const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const emit = defineEmits<{
  back: [];
  /** The user wants to change who can join. */
  openAccess: [];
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
  access,
  allowsFalseNames,
  hamachiText,
} = useInvite(
  () => server,
  () => state,
);

// The user comes back from installing Hamachi, or from connecting the cable
const readAgain = () => void read();
window.addEventListener("focus", readAgain);
onScopeDispose(() => window.removeEventListener("focus", readAgain));

const MODDED: readonly Server["loader"][] = ["forge", "neoforge", "fabric"];
const mods = computed(() =>
  MODDED.includes(server.loader)
    ? t("invite.mods", { loader: t(`loader.${server.loader}`) })
    : null,
);

/** Why there are not all the addresses, and how to have them. */
const reach = computed(() => {
  if (!reachText.value) return null;
  const why = t(reachText.value, { only: addresses.value?.only });
  const option = t("game.options.server-ip");
  const isDocker = server.runtime === "docker";
  return `${why} ${t(isDocker ? "invite.reach.fixDocker" : "invite.reach.fixNative", { option })}`;
});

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
/** Adds the advice only if the page explains Hamachi. */
function withHamachi(text: string, advice: "better" | "instead") {
  return shown.value.includes("hamachi") ? `${t(text)} ${t(`invite.hamachi.${advice}`)}` : t(text);
}

const homes = computed(() => addresses.value?.homes ?? []);
const hamachiSteps = computed(() => [
  t("invite.hamachi.install"),
  t("invite.hamachi.network"),
  t(hamachiText.value, { port: addresses.value?.port }),
]);
const routerSteps = computed(() => {
  const port = addresses.value?.port;
  const { router, computer } = homes.value[0] ?? {};
  return [
    router ? t("invite.router.enter", { router }) : t("invite.router.enterUsual"),
    t("invite.router.find"),
    t(addPortText(port, computer), { port, computer }),
    t("invite.router.check"),
  ];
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
</script>

<template>
  <article class="appear @container flex flex-col gap-5">
    <header class="grid gap-3">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="min-w-0">
          <h2 class="text-2xl font-semibold wrap-anywhere" tabindex="-1">
            {{ t("invite.title", { name: server.name }) }}
          </h2>
          <p class="text-muted">
            <ServerStatus class="font-medium text-text" :status="state" />
            <template v-if="addresses?.port"> · {{ t("port", { port: addresses.port }) }}</template>
          </p>
        </div>
        <button type="button" class="btn" @click="emit('back')">{{ t("invite.back") }}</button>
      </div>
      <p v-if="shown.length" class="text-muted">
        {{ t("invite.text") }} <template v-if="mods">{{ mods }}</template>
      </p>
      <p v-if="error" role="alert" class="wrap-anywhere text-warn select-text">
        {{ t("invite.error") }}: {{ error }}
      </p>
      <p v-if="reach" class="wrap-anywhere text-warn select-text">{{ reach }}</p>
      <p v-if="shown.length && addresses?.port === null" class="text-warn">
        {{ t("invite.unknownPort") }}
      </p>
    </header>

    <p v-if="isLoading" class="rounded-xl bg-raised p-4 text-muted">{{ t("invite.loading") }}</p>
    <template v-else>
      <div
        v-if="shown.includes('outside')"
        class="grid gap-5"
        :class="{ '@2xl:grid-cols-2': shown.includes('home') }"
      >
        <section
          v-if="shown.includes('home')"
          class="flex flex-col gap-3 rounded-xl bg-raised p-4"
          :aria-labelledby="`${id}-home`"
        >
          <div>
            <h3 :id="`${id}-home`" class="font-medium">{{ t("invite.home.title") }}</h3>
            <p class="text-sm text-muted">
              {{ t(homes.length > 1 ? "invite.home.several" : "invite.home.text") }}
            </p>
          </div>
          <template v-if="homes.length">
            <div v-for="home in homes" :key="home.computer" class="grid gap-1">
              <p v-if="homes.length > 1" class="text-sm font-medium wrap-anywhere">
                {{ home.name }}
              </p>
              <CopyAddress :address="home.address" />
            </div>
            <p class="mt-auto text-sm text-muted">{{ t("invite.home.change") }}</p>
          </template>
          <p v-else class="text-sm text-warn">{{ t("invite.home.none") }}</p>
        </section>
        <section
          class="flex flex-col gap-3 rounded-xl bg-raised p-4"
          :aria-labelledby="`${id}-outside`"
        >
          <div class="grid gap-1 text-sm">
            <h3 :id="`${id}-outside`" class="text-base font-medium">
              {{ t("invite.outside.title") }}
            </h3>
            <p :id="`${id}-step`" role="status" :class="outsideColor">{{ outsideText }}</p>
            <p v-if="canBeOld" class="text-muted">{{ t("invite.outside.oldNote") }}</p>
            <p v-if="addresses?.vpn" :id="`${id}-vpn`" class="text-warn">{{ t("invite.vpn") }}</p>
          </div>
          <p v-if="failure" role="alert" class="text-sm wrap-anywhere text-warn select-text">
            {{ failure }}
          </p>
          <template v-if="publicAddress">
            <CopyAddress :address="publicAddress" />
            <p v-if="isIpv6" class="text-sm text-warn">
              {{ withHamachi("invite.outside.ipv6", "better") }}
            </p>
            <p v-else class="text-sm text-muted">{{ t("invite.outside.change") }}</p>
          </template>
          <!-- It stays there also when it cannot do anything, because the focus would be lost -->
          <button
            type="button"
            class="btn mt-auto self-start"
            :aria-disabled="!canCheck"
            :aria-describedby="addresses?.vpn ? `${id}-step ${id}-vpn` : `${id}-step`"
            @click="check"
          >
            {{ t(hasResult ? "invite.outside.again" : "invite.outside.check") }}
          </button>
        </section>
      </div>

      <section
        v-if="shown.includes('hamachi')"
        class="grid gap-4 rounded-xl bg-raised p-4"
        :aria-labelledby="`${id}-hamachi`"
      >
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="min-w-0 flex-1 basis-72">
            <h3 :id="`${id}-hamachi`" class="font-medium">{{ t("invite.hamachi.title") }}</h3>
            <p class="text-sm text-muted">{{ t("invite.hamachi.text") }}</p>
          </div>
          <button type="button" class="btn" @click="openHamachi">
            {{ t("invite.hamachi.open") }}
          </button>
        </div>
        <p v-if="linkError" role="alert" class="text-sm wrap-anywhere text-warn select-text">
          {{ linkError }}
        </p>
        <InviteSteps :steps="hamachiSteps" />
        <CopyAddress v-if="addresses?.hamachi" :address="addresses.hamachi" />
      </section>

      <section
        v-if="shown.includes('router')"
        class="grid gap-4 rounded-xl bg-raised p-4"
        :aria-labelledby="`${id}-router`"
      >
        <div>
          <h3 :id="`${id}-router`" class="font-medium">{{ t("invite.router.title") }}</h3>
          <p class="text-sm text-muted">
            {{ isIpv6 ? withHamachi("invite.router.ipv6", "better") : t("invite.router.text") }}
          </p>
        </div>
        <template v-if="!isIpv6">
          <InviteSteps :steps="routerSteps" />
          <p class="text-sm text-muted">
            {{ withHamachi("invite.router.sharedAddress", "instead") }}
          </p>
        </template>
      </section>
    </template>

    <section
      class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-raised p-4"
      :aria-labelledby="`${id}-access`"
    >
      <div class="min-w-0 flex-1 basis-72">
        <h3 :id="`${id}-access`" class="font-medium">{{ t("invite.access.title") }}</h3>
        <p class="text-sm" :class="access === 'off' ? 'text-warn' : 'text-muted'">
          {{ t(ACCESS_TEXTS[access]) }}
        </p>
        <p v-if="allowsFalseNames" class="text-sm text-warn">{{ t("invite.access.falseNames") }}</p>
      </div>
      <button type="button" class="btn" @click="emit('openAccess')">
        {{ t("invite.access.open") }}
      </button>
    </section>
  </article>
</template>
