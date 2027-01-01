import { computed, onScopeDispose, readonly, shallowRef, watchEffect } from "vue";
import { useI18n } from "vue-i18n";
import {
  ACCENTS,
  savePreferences,
  setTrayTexts,
  type Accent,
  type Preferences,
  type TrayTexts,
} from "./api";
import { isLanguage, pickLanguage } from "./languages";

const DEFAULTS: Preferences = {
  showSkins: false,
  theme: "system",
  accent: "amethyst",
  language: "system",
  stayInTray: true,
  findUpdates: true,
  animations: true,
  effects: true,
  hardwareAcceleration: true,
};
/** The page needs the look before the settings arrive, so that the window does not flash. The
 * settings of the app are the ones that count. */
const LAST_LOOK = "last-look";

const current = shallowRef<Preferences>({ ...DEFAULTS, ...lastLook() });
export const preferences = readonly(current);

function lastLook(): Partial<Preferences> {
  const text = localStorage.getItem(LAST_LOOK) ?? "";
  const [theme, language, accent, ...off] = text.split(" ");
  return {
    ...((theme === "dark" || theme === "light") && { theme }),
    ...(isLanguage(language) && { language }),
    ...(isAccent(accent) && { accent }),
    ...(off.includes("still") && { animations: false }),
    ...(off.includes("flat") && { effects: false }),
  };
}

function isAccent(name: string | undefined): name is Accent {
  return ACCENTS.some((accent) => accent === name);
}

/** What the core read when the app opened. It gives the other settings too, which are not for here. */
export function setPreferences(settings: Preferences) {
  const { showSkins, theme, accent, language, stayInTray, findUpdates } = settings;
  const { animations, effects, hardwareAcceleration } = settings;
  current.value = {
    showSkins,
    theme,
    accent,
    // Another version of the app can have more
    language: isLanguage(language) ? language : "system",
    stayInTray,
    findUpdates,
    animations,
    effects,
    hardwareAcceleration,
  };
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
  const { t, tm, rt, locale } = useI18n();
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
    locale.value = language === "system" ? pickLanguage(navigator.language) : language;
    document.documentElement.lang = locale.value;
  });
  watchEffect(() => {
    const { accent, animations, effects } = current.value;
    Object.assign(document.documentElement.dataset, {
      accent,
      motion: animations ? "on" : "off",
      effects: effects ? "on" : "off",
    });
  });
  watchEffect(() => {
    const { theme, language, accent, animations, effects } = current.value;
    const off = [!animations && "still", !effects && "flat"].filter(Boolean);
    localStorage.setItem(LAST_LOOK, [theme, language, accent, ...off].join(" "));
  });
  watchEffect(() => {
    /** The codes of an error with their texts. */
    const codes = (group: Record<string, string>) =>
      Object.fromEntries(Object.entries(group).map(([code, text]) => [code, rt(text)]));
    const texts: TrayTexts = {
      serverIsOn: t("leave.tooltip"),
      open: t("leave.open"),
      stopAndQuit: t("tray.stopAndQuit"),
      quit: t("leave.close"),
      shutdown: t("leave.shutdown"),
      start: t("turnOn"),
      save: t("tray.save"),
      backUp: t("backups.create"),
      stop: t("turnOff"),
      cancel: t("cancel"),
      running: t("state.running"),
      starting: t("state.starting"),
      stopping: t("state.stopping"),
      stopped: t("state.stopped"),
      unknown: t("state.unknown"),
      openedOutside: t("tray.openedOutside"),
      backingUp: t("work.backup"),
      restoring: t("work.restore"),
      backedUp: t("work.done.backup"),
      backupFailed: t("tray.backupFailed"),
      restoreFailed: t("tray.restoreFailed"),
      saved: t("tray.saved"),
      failed: t("actionFailed"),
      closedAlone: t("tray.closedAlone"),
      dockerFailed: t("tray.dockerFailed"),
      askStop: t("tray.askStop", { name: "{name}" }),
      askQuit: t("tray.askQuit"),
      askQuitRestarting: t("leave.restarting"),
      askQuitCreating: t("leave.creating"),
      askQuitUnsaved: t("leave.drafts"),
      restartIn: t("tasks.chat.restartIn", { minutes: "{minutes}" }),
      restartInOne: t("tasks.chat.restartInOne"),
      restartWaits: t("tasks.chat.restartWaits"),
      errors: { ...codes(tm("errors")), ...codes(tm("backups.error")) },
    };
    // Without them, the icon has its texts in English
    setTrayTexts(texts).catch(() => undefined);
  });
}
