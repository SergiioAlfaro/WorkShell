import * as AlertDialog from "@radix-ui/react-alert-dialog";
import { TriangleAlert } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { AppError } from "@/shared/ipc/bindings/AppError";
import { api } from "@/shared/ipc/client";

import { Button } from "./Button";
import { ErrorMessage } from "./ErrorMessage";
import { Field } from "./Field";

/** Destructive reset: the user must type RESET. The safe action has focus. */
export function ConfirmResetDialog({ trigger, onDone }: { trigger: React.ReactNode; onDone: () => void }) {
  const { t } = useTranslation(["lock", "common"]);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.vaultReset(text);
      onDone();
    } catch (e) {
      setError(e as AppError);
    } finally {
      setBusy(false);
    }
  };

  return (
    <AlertDialog.Root onOpenChange={() => { setText(""); setError(null); }}>
      <AlertDialog.Trigger asChild>{trigger}</AlertDialog.Trigger>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 bg-black/50" />
        <AlertDialog.Content className="fixed top-1/2 left-1/2 w-[min(32rem,92vw)] -translate-x-1/2 -translate-y-1/2 rounded-xl border border-border bg-surface-raised p-6 shadow-xl">
          <AlertDialog.Title className="flex items-center gap-2 text-lg font-semibold text-danger">
            <TriangleAlert className="size-5" aria-hidden />
            {t("reset.title")}
          </AlertDialog.Title>
          <AlertDialog.Description className="mt-3 text-sm text-muted">{t("reset.body")}</AlertDialog.Description>
          <Field
            className="mt-4"
            label={t("reset.instruction")}
            placeholder={t("reset.placeholder")}
            value={text}
            onChange={(e) => setText(e.target.value)}
            autoComplete="off"
            spellCheck={false}
          />
          <div className="mt-3">
            <ErrorMessage error={error} />
          </div>
          <div className="mt-6 flex justify-end gap-2">
            <AlertDialog.Cancel asChild>
              <Button variant="secondary" autoFocus>
                {t("common:actions.cancel")}
              </Button>
            </AlertDialog.Cancel>
            <Button variant="danger" busy={busy} disabled={text !== "RESET"} onClick={submit}>
              {t("reset.confirm")}
            </Button>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
