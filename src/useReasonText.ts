import { useI18n } from "vue-i18n";
import type { ServerState } from "./api";
import { useErrorText } from "./errors";

/** Why a server is in its state, or null if there is nothing to say. */
export function useReasonText() {
  const { t } = useI18n();
  const errorText = useErrorText();
  return (state: ServerState | undefined) => {
    const reason = state && "reason" in state ? state.reason : null;
    // `ServerCrash` explains a server that closed by itself
    if (!reason || reason.code === "closed") return null;
    return reason.code === "other" ? errorText(reason.detail) : t(`reason.${reason.code}`);
  };
}
