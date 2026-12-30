<script setup lang="ts">
import { computed, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { Preferences } from "../api";
import { useErrorText } from "../errors";
import { changePreferences, preferences } from "../preferences";
import AppDialog from "./AppDialog.vue";
import ChoiceGroup from "./ChoiceGroup.vue";

const { t } = useI18n();
const errorText = useErrorText();
const id = useId();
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

const themes = computed(() =>
  (["system", "dark", "light"] as const).map((value) => ({ value, text: t(`app.themes.${value}`) })),
);
/** Each language has its own name, so that somebody can find the way back. */
const languages = computed(
  () =>
    [
      { value: "system", text: t("app.systemLanguage") },
      { value: "es", text: "Español" },
      { value: "en", text: "English" },
    ] as const,
);

async function changeTray(event: Event) {
  if (!(event.target instanceof HTMLInputElement)) return;
  const box = event.target;
  await change({ stayInTray: box.checked });
  box.checked = preferences.value.stayInTray;
}
</script>

<template>
  <button
    type="button"
    class="flex items-center justify-center gap-2 rounded-lg px-4 py-2 text-sm text-muted transition-colors hover:bg-raised hover:text-text"
    @click="isOpen = true"
  >
    <svg viewBox="0 0 16 16" class="size-4 shrink-0" aria-hidden="true">
      <path
        d="M2 4.500h6m4 0h2M2 11.500h2m4 0h6"
        fill="none"
        stroke="currentColor"
        stroke-width="1.700"
        stroke-linecap="round"
      />
      <circle cx="10" cy="4.500" r="1.900" fill="none" stroke="currentColor" stroke-width="1.700" />
      <circle cx="6" cy="11.500" r="1.900" fill="none" stroke="currentColor" stroke-width="1.700" />
    </svg>
    {{ t("app.settings") }}
  </button>
  <AppDialog v-if="isOpen" :title="t('app.settings')" @close="isOpen = false">
    <div class="mt-3 grid gap-5">
      <ChoiceGroup
        :chosen="preferences.theme"
        :label="t('app.theme')"
        :options="themes"
        @choose="change({ theme: $event })"
      />
      <ChoiceGroup
        :chosen="preferences.language"
        :label="t('app.language')"
        :options="languages"
        @choose="change({ language: $event })"
      />
      <div class="flex items-start gap-3">
        <input
          :id="`${id}-tray`"
          type="checkbox"
          class="mt-1 size-4"
          :checked="preferences.stayInTray"
          :aria-describedby="`${id}-tray-text`"
          @change="changeTray"
        />
        <div>
          <label :for="`${id}-tray`" class="text-text">{{ t("app.stayInTray") }}</label>
          <p :id="`${id}-tray-text`" class="text-sm">{{ t("app.stayInTrayText") }}</p>
        </div>
      </div>
      <p v-if="error" role="alert" class="text-warn">{{ t("app.error") }}: {{ error }}</p>
    </div>
    <template #actions>
      <button type="button" class="btn" autofocus @click="isOpen = false">
        {{ t("app.close") }}
      </button>
    </template>
  </AppDialog>
</template>
