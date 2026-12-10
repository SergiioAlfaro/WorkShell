import { create } from "zustand";
import { useTranslation } from "react-i18next";

import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";

interface Pending {
  label: string;
  failures: number;
  minutes: number;
  resolve: (ok: boolean) => void;
}

const useAuthRetry = create<{ pending: Pending | null }>(() => ({ pending: null }));

/** Asks whether to try again after repeated failed logins (SECURITY §4). */
export function confirmAuthRetry(label: string, failures: number, minutes: number): Promise<boolean> {
  return new Promise((resolve) => {
    useAuthRetry.getState().pending?.resolve(false);
    useAuthRetry.setState({ pending: { label, failures, minutes, resolve } });
  });
}

export function AuthRetryDialog() {
  const { t } = useTranslation("sessions");
  const pending = useAuthRetry((s) => s.pending);
  if (!pending) return null;
  const answer = (ok: boolean) => {
    useAuthRetry.setState({ pending: null });
    pending.resolve(ok);
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => !open && answer(false)}
      title={t("authRetry.title")}
      tone="warning"
      size="sm"
      footer={
        <>
          <Button onClick={() => answer(false)} data-autofocus>
            {t("authRetry.cancel")}
          </Button>
          <Button variant="primary" onClick={() => answer(true)} data-auth-retry-confirm>
            {t("authRetry.confirm")}
          </Button>
        </>
      }
    >
      <p className="text-sm">{t("authRetry.body", { label: pending.label, count: pending.failures, minutes: pending.minutes })}</p>
      <p className="mt-2 text-sm text-muted">{t("authRetry.why")}</p>
    </Dialog>
  );
}
