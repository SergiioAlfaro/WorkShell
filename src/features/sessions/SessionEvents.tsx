import { ShieldX } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import { useData } from "@/app/dataStore";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { SessionInfo } from "@/shared/ipc/bindings/SessionInfo";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { useErrorText } from "@/shared/ui/ErrorMessage";
import { notifyAway } from "@/features/settings/notifications";
import { toast } from "@/shared/ui/toast";

interface Recorded {
  source: "app" | "user" | "system";
  path: string;
  line: number;
  fingerprint: string;
  keyType: string;
}

/** Keeps sessions in sync and reports results (toasts, changed host key). */
export function SessionEvents() {
  const { t } = useTranslation("sessions");
  const errorText = useErrorText();
  const apply = useData((s) => s.applySession);
  const [changed, setChanged] = useState<{ info: SessionInfo; error: AppError } | null>(null);

  useEffect(() => {
    const sub = api.onSession((s) => {
      const previous = useData.getState().sessions[s.id];
      apply(s);
      if (s.state === "connected" && previous?.state !== "connected") {
        if (!s.background) toast({ tone: "success", title: t("toast.connected", { label: s.label }) });
      } else if (s.state === "failed" && s.error) {
        if (s.error.code === "SSH_HOST_KEY_CHANGED") setChanged({ info: s, error: s.error });
        // Background sessions (transfers, bulk) report failures in their own results.
        else if (!s.background && s.error.code !== "AUTH_CANCELLED" && s.error.code !== "SSH_HOST_KEY_REJECTED")
          toast({ tone: "error", title: t("toast.failed", { label: s.label }), body: errorText(s.error) ?? undefined });
      } else if (s.state === "disconnected") {
        toast({ tone: "warning", title: t("toast.dropped", { label: s.label }) });
        if (previous?.state !== "disconnected") void notifyAway("disconnects", t("toast.dropped", { label: s.label }), t("notify.dropped"));
      }
    });
    return () => void sub.then((u) => u());
  }, [apply, t, errorText]);

  return changed ? <HostKeyChangedDialog info={changed.info} error={changed.error} onClose={() => setChanged(null)} /> : null;
}

/** SECURITY §6.2: no way to continue from here. */
function HostKeyChangedDialog({ info, error, onClose }: { info: SessionInfo; error: AppError; onClose: () => void }) {
  const { t } = useTranslation("sessions");
  const navigate = useNavigate();
  const d = (error.details ?? {}) as { presented?: string; keyType?: string; recorded?: Recorded };
  const conn = useData.getState().connections.find((c) => c.id === info.connectionId);
  const token = conn ? (conn.port === 22 ? conn.host : `[${conn.host}]:${conn.port}`) : "";
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      tone="danger"
      size="lg"
      title={
        <span className="flex items-center gap-2 text-danger">
          <ShieldX className="size-5" aria-hidden />
          {t("changed.title")}
        </span>
      }
      description={t("changed.body", { host: info.label })}
      footer={
        <>
          {d.recorded?.source === "app" && (
            <Button
              onClick={() => {
                onClose();
                void navigate("/settings#known-hosts");
              }}
            >
              {t("changed.openKnownHosts")}
            </Button>
          )}
          <Button variant="primary" autoFocus onClick={onClose}>
            {t("changed.close")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4 text-sm">
        <p>{t("changed.causes")}</p>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 rounded-lg bg-danger/10 p-4">
          <dt className="text-muted">{t("changed.recorded")}</dt>
          <dd className="font-mono break-all" data-selectable>
            {d.recorded?.keyType} {d.recorded?.fingerprint}
          </dd>
          <dt className="text-muted">{t("changed.presented")}</dt>
          <dd className="font-mono break-all text-danger" data-selectable>
            {d.keyType} {d.presented}
          </dd>
        </dl>
        {d.recorded && <p className="text-muted">{t("changed.where", { path: d.recorded.path, line: d.recorded.line })}</p>}
        <p className="font-medium">{d.recorded?.source === "app" ? t("changed.whatApp") : t("changed.whatUser", { token })}</p>
      </div>
    </Dialog>
  );
}
