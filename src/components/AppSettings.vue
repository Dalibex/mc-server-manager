<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { openLink, type Preferences } from "../api";
import { useErrorText } from "../errors";
import { isLanguage, LANGUAGES } from "../languages";
import { changePreferences, preferences } from "../preferences";
import AccentChoice from "./AccentChoice.vue";
import AppDialog from "./AppDialog.vue";
import ChoiceGroup from "./ChoiceGroup.vue";
import PanelButton from "./PanelButton.vue";
import SettingCheck from "./SettingCheck.vue";

const { isCollapsed } = defineProps<{
  isCollapsed: boolean;
  /** The one of the app. */
  version: string | undefined;
}>();
const { t } = useI18n();
const errorText = useErrorText();
const isOpen = shallowRef(false);
const error = shallowRef<string | null>(null);

async function change(changes: Partial<Preferences>) {
  error.value = null;
  try {
    await changePreferences(changes);
  } catch (reason) {
    error.value = errorText(reason);
  }
}

async function openAuthor() {
  error.value = null;
  try {
    await openLink("author");
  } catch (reason) {
    error.value = errorText(reason);
  }
}

const themes = computed(() =>
  (["system", "dark", "light"] as const).map((value) => ({ value, text: t(`app.themes.${value}`) })),
);
const languages = computed<{ value: Preferences["language"]; text: string }[]>(() => [
  { value: "system", text: t("app.systemLanguage") },
  ...Object.keys(LANGUAGES)
    .filter(isLanguage)
    .map((value) => ({ value, text: LANGUAGES[value].name })),
]);

/** Only Windows lets the app install its new version alone, and choose what draws the page. */
const isWindows = navigator.userAgent.includes("Windows");
const updatesText = computed(() =>
  t(isWindows ? "app.findUpdatesText" : "app.findUpdatesTextOther"),
);
</script>

<template>
  <PanelButton
    class="btn-quiet py-2"
    :text="t('app.settings')"
    :is-collapsed="isCollapsed"
    @click="isOpen = true"
  >
    <path
      d="M2 4.500h6m4 0h2M2 11.500h2m4 0h6"
      fill="none"
      stroke="currentColor"
      stroke-width="1.700"
      stroke-linecap="round"
    />
    <circle cx="10" cy="4.500" r="1.900" fill="none" stroke="currentColor" stroke-width="1.700" />
    <circle cx="6" cy="11.500" r="1.900" fill="none" stroke="currentColor" stroke-width="1.700" />
  </PanelButton>
  <AppDialog v-if="isOpen" :title="t('app.settings')" @close="isOpen = false">
    <div class="mt-1 grid gap-4">
      <ChoiceGroup
        :chosen="preferences.theme"
        :label="t('app.theme')"
        :options="themes"
        @choose="change({ theme: $event })"
      />
      <AccentChoice :chosen="preferences.accent" @choose="change({ accent: $event })" />
      <ChoiceGroup
        :chosen="preferences.language"
        :label="t('app.language')"
        :options="languages"
        @choose="change({ language: $event })"
      />
      <div
        class="divide-y divide-line rounded-xl bg-base *:min-h-14 *:items-center *:px-4 *:py-1 [&_input]:mt-0"
      >
        <SettingCheck
          :is-on="preferences.animations"
          :text="t('app.animations')"
          :save="(animations) => change({ animations })"
        />
        <SettingCheck
          :is-on="preferences.effects"
          :text="t('app.effects')"
          :save="(effects) => change({ effects })"
        />
        <SettingCheck
          v-if="isWindows"
          :is-on="preferences.hardwareAcceleration"
          :text="t('app.hardwareAcceleration')"
          :note="t('app.hardwareAccelerationText')"
          :save="(hardwareAcceleration) => change({ hardwareAcceleration })"
        />
        <SettingCheck
          :is-on="preferences.stayInTray"
          :text="t('app.stayInTray')"
          :note="t('app.stayInTrayText')"
          :save="(stayInTray) => change({ stayInTray })"
        />
        <SettingCheck
          :is-on="preferences.findUpdates"
          :text="t('app.findUpdates')"
          :note="updatesText"
          :save="(findUpdates) => change({ findUpdates })"
        />
      </div>
      <p v-if="error" role="alert" class="text-warn">{{ t("app.error") }}: {{ error }}</p>
    </div>
    <template #actions>
      <p class="mr-auto flex items-center gap-3 text-sm text-muted">
        <span v-if="version">{{ t("app.version", { version }) }}</span>
        <button
          type="button"
          class="rounded underline underline-offset-2 hover:text-brand"
          title="github.com/Dalibex"
          @click="openAuthor"
        >
          {{ t("app.madeBy") }}
        </button>
      </p>
      <button type="button" class="btn" autofocus @click="isOpen = false">
        {{ t("app.close") }}
      </button>
    </template>
  </AppDialog>
</template>
