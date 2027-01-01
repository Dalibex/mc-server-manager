import { useI18n } from "vue-i18n";
import { isCreateError, isWorkError } from "./api";

const CODES = ["busy", "unsupported", "denied", "invalid", "notFound", "timeout", "closed", "sameProject", "noAnswer", "noFolder", "shuttingDown", "closing", "noPermission", "mustBeStopped", "unknownState", "otherWorld", "noAccount", "noInternet", "mojangBusy", "damagedWhitelist", "folderInUsebrokenFile", "twoServers", "fileChanged", "notSafe"] as const;

/** Returns a function that explains an error of a command. Some come from the system, as text. */
export function useErrorText() {
  const { t } = useI18n();
  return (reason: unknown) => {
    const text = String(reason);
    const code = CODES.find((known) => text === `code:${known}`);
    return code ? t(`errors.${code}`) : text;
  };
}

/** Also explains why a backup or a restore failed. */
export function useWorkErrorText() {
  const { t } = useI18n();
  const errorText = useErrorText();
  return (reason: unknown) => {
    if (!isWorkError(reason)) return errorText(reason);
    const text = t(`backups.error.${reason.code}`);
    return "detail" in reason ? `${text}: ${errorText(reason.detail)}` : text;
  };
}

/** Also explains why a server could not be created, or cannot have a name. */
export function useCreateErrorText() {
  const { t } = useI18n();
  const errorText = useErrorText();
  return (reason: unknown) => {
    if (!isCreateError(reason)) return errorText(reason);
    if (reason.code === "name") return t(`newServer.nameProblem.${reason.detail}`);
    if (reason.code === "other") return errorText(reason.detail);
    const text = t(`newServer.error.${reason.code}`);
    return "detail" in reason ? `${text} (${reason.detail})` : text;
  };
}
