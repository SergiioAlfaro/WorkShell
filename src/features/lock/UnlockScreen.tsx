import { Lock } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import { useAppStore } from "@/app/store";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { ConfirmResetDialog } from "@/shared/ui/ConfirmResetDialog";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";
import { PasswordField } from "@/shared/ui/Field";

import { LockLayout } from "./LockLayout";

export function UnlockScreen({ initialRetryAfterMs = null }: { initialRetryAfterMs?: number | null }) {
  const { t } = useTranslation("lock");
  const setPhase = useAppStore((s) => s.setPhase);
  const reason = useAppStore((s) => s.lastLockReason);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [waitUntil, setWaitUntil] = useState<number | null>(() =>
    initialRetryAfterMs ? Date.now() + initialRetryAfterMs : null,
  );
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!waitUntil) return;
    const id = window.setInterval(() => {
      const n = Date.now();
      setNow(n);
      if (n >= waitUntil) {
        setWaitUntil(null);
        setError(null);
      }
    }, 250);
    return () => window.clearInterval(id);
  }, [waitUntil]);

  const waitSeconds = waitUntil ? Math.max(1, Math.ceil((waitUntil - now) / 1000)) : 0;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!password || busy || waitUntil) return;
    setBusy(true);
    setError(null);
    try {
      const status = await api.vaultUnlock(password);
      setPassword("");
      setPhase(status.state);
    } catch (err) {
      const appErr = err as AppError;
      setPassword("");
      setError(appErr);
      if (appErr.code === "VAULT_THROTTLED" && appErr.retryAfterMs) {
        setWaitUntil(Date.now() + appErr.retryAfterMs);
      }
      setBusy(false);
    }
  };

  return (
    <LockLayout>
      <form className="flex flex-col gap-5" onSubmit={submit} noValidate>
        <div>
          <h1 className="flex items-center gap-2 text-xl font-semibold tracking-tight">
            <Lock className="size-5 text-primary" aria-hidden />
            {t("unlock.title")}
          </h1>
          <p className="mt-1 text-sm text-muted">
            {reason === "inactivity" ? t("unlock.lockedReasonInactivity") : t("unlock.subtitle")}
          </p>
        </div>
        <PasswordField
          label={t("unlock.password")}
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoFocus
          disabled={busy}
        />
        {waitUntil ? (
          <p role="status" className="text-sm font-medium text-warning">{t("unlock.throttled", { seconds: waitSeconds })}</p>
        ) : (
          <ErrorMessage error={error} />
        )}
        <Button type="submit" variant="primary" busy={busy} disabled={!password || !!waitUntil}>
          {busy ? t("unlock.unlocking") : t("unlock.submit")}
        </Button>
        <ConfirmResetDialog
          trigger={
            <button type="button" className="self-center text-xs text-muted underline-offset-2 hover:text-text hover:underline">
              {t("unlock.forgot")}
            </button>
          }
          onDone={() => setPhase("uninitialized")}
        />
      </form>
    </LockLayout>
  );
}
