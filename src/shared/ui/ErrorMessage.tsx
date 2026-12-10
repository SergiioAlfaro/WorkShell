import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { AppError } from "@/shared/ipc/bindings/AppError";

/** Translates an AppError into a user message (backend sends only codes). */
export function useErrorText() {
  const { t, i18n } = useTranslation("errors");
  return (e: AppError | null): string | null => {
    if (!e) return null;
    const reason = typeof e.details?.["reason"] === "string" ? (e.details["reason"] as string) : null;
    if (e.code === "PASSWORD_POLICY" && reason && i18n.exists(`errors:policy.${reason}`)) {
      return t(`policy.${reason}`);
    }
    if (e.code === "SSH_KEY_FILE" && reason && i18n.exists(`errors:keyFile.${reason}`)) {
      return t(`keyFile.${reason}`);
    }
    let text = i18n.exists(`errors:${e.code}`) ? t(e.code) : t("UNKNOWN");
    if (e.code === "AUTH_FAILED" && e.details?.["agentUnavailable"] === true) {
      text += ` ${t("agentUnavailable")}`;
    }
    const jump = e.details?.["jumpHost"];
    if (typeof jump === "string") text += ` ${t("viaJump", { jump })}`;
    return text;
  };
}

export function ErrorMessage({ error }: { error: AppError | null }) {
  const { t } = useTranslation("errors");
  const text = useErrorText()(error);
  if (!error || !text) return null;
  return (
    <div role="alert" className="flex items-start gap-2 rounded-lg border border-danger/40 bg-danger/10 p-3 text-sm text-danger">
      <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
      <div>
        <p className="font-medium">{text}</p>
        {error.category === "internal" || error.category === "storage" || error.code === "SSH_PROTOCOL" ? (
          <p className="mt-1 text-xs opacity-80">{t("code", { code: error.code })}</p>
        ) : null}
      </div>
    </div>
  );
}
