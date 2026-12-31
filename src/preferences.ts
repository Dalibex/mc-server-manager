import { computed, onScopeDispose, readonly, shallowRef, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import { savePreferences, setTrayTexts, type Preferences } from "./api";
import { pickLocale } from "./i18n";

const DEFAULTS: Preferences = {
  showSkins: false,
  theme: "system",
  language: "system",
  stayInTray: true,
};
/** The page needs the look before the settings arrive, so that the window does not flash. The
 * settings of the app are the ones that count. */
const LAST_LOOK = "last-look";

const current = shallowRef<Preferences>({ ...DEFAULTS, ...lastLook() });
export const preferences = readonly(current);

function lastLook(): Partial<Preferences> {
  const text = localStorage.getItem(LAST_LOOK) ?? "";
  const [theme, language] = text.split(" ");
  return {
    ...((theme === "dark" || theme === "light") && { theme }),
    ...((language === "en" || language === "es") && { language }),
  };
}

/** What the core read when the app opened. */
export function setPreferences({ showSkins, theme, language, stayInTray }: Preferences) {
  current.value = { showSkins, theme, language, stayInTray };
}

/** Each change waits for the one before, because it sends all the preferences. */
let saving: Promise<void> = Promise.resolve();
export function changePreferences(changes: Partial<Preferences>): Promise<void> {
  const change = saving.then(async () => {
    const next = { ...current.value, ...changes };
    await savePreferences(next);
    current.value = next;
  });
  saving = change.catch(() => undefined);
  return change;
}

/** Applies the theme and the language to the page while the app is open. */
export function useLook() {
  const { t, locale } = useI18n();
  const systemIsLight = window.matchMedia("(prefers-color-scheme: light)");
  const isSystemLight = shallowRef(systemIsLight.matches);
  const notice = () => (isSystemLight.value = systemIsLight.matches);
  systemIsLight.addEventListener("change", notice);
  onScopeDispose(() => systemIsLight.removeEventListener("change", notice));

  const theme = computed(() => {
    const { theme } = current.value;
    return theme === "system" ? (isSystemLight.value ? "light" : "dark") : theme;
  });
  watchEffect(() => {
    document.documentElement.dataset.theme = theme.value;
  });
  watchEffect(() => {
    const { language } = current.value;
    locale.value = language === "system" ? pickLocale(navigator.language) : language;
    document.documentElement.lang = locale.value;
  });
  watchEffect(() => {
    const { theme, language } = current.value;
    localStorage.setItem(LAST_LOOK, `${theme} ${language}`);
  });
  watchEffect(() => {
    const texts = {
      serverIsOn: t("leave.tooltip"),
      open: t("leave.open"),
      stopAndQuit: t("leave.stop"),
      quit: t("leave.close"),
      shutdown: t("leave.shutdown"),
    };
    // Without them, the icon has its texts in English
    setTrayTexts(texts).catch(() => undefined);
  });
}
