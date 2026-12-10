import { File, Folder } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ConflictDecision } from "@/shared/ipc/bindings/ConflictDecision";
import type { TransferInfo } from "@/shared/ipc/bindings/TransferInfo";
import { api } from "@/shared/ipc/client";
import { formatBytes, formatDate } from "@/shared/format";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { notifyAway } from "@/features/settings/notifications";
import { toast } from "@/shared/ui/toast";

import { usePanels } from "./panelStore";
import { isFinished, useTransfers } from "./transferStore";

/**
 * Keeps the queue in sync, refreshes the panels when a transfer ends and
 * asks conflict questions wherever the user is.
 */
export function TransferEvents() {
  const { t } = useTranslation("transfer");
  useEffect(() => {
    const sub = api.onTransfer((info) => {
      const before = useTransfers.getState().transfers.find((x) => x.id === info.id);
      useTransfers.getState().apply(info);
      // Bulk transfers report in «Bulk operations», not one toast per server.
      if (isFinished(info) && (!before || !isFinished(before)) && !info.bulkId) {
        usePanels.getState().bump(info.direction === "upload" ? "remote" : "local");
        if (info.state === "completed") toast({ tone: "success", title: t("toast.done"), body: info.names.join(", ") });
        else if (info.state === "partial") toast({ tone: "warning", title: t("toast.partial"), body: info.names.join(", ") });
        else if (info.state === "failed") toast({ tone: "error", title: t("toast.failed"), body: info.names.join(", ") });
        const title = info.state === "completed" ? t("toast.done") : info.state === "partial" ? t("toast.partial") : info.state === "failed" ? t("toast.failed") : null;
        // Desktop notifications can outlive the lock (notification history,
        // lock screen): only the server's name, never file names (SECURITY §9).
        if (title) void notifyAway("transfers", title, info.label);
      }
    });
    api.transfersList().then((l) => useTransfers.getState().load(l), () => undefined);
    return () => void sub.then((u) => u());
  }, [t]);
  return <ConflictHost />;
}

/** One question at a time, oldest transfer first (RF-FT-09). */
function ConflictHost() {
  const waiting = useTransfers((s) => s.transfers.find((x) => x.state === "waiting_conflict" && x.conflict));
  return waiting ? <ConflictDialog key={waiting.conflict!.id} transfer={waiting} /> : null;
}

function ConflictDialog({ transfer }: { transfer: TransferInfo }) {
  const { t, i18n } = useTranslation(["transfer", "common"]);
  const pending = transfer.conflict!;
  const c = pending.conflict;
  const [all, setAll] = useState(false);
  const [busy, setBusy] = useState(false);
  const name = c.relative.split("/").pop() ?? c.relative;
  const answer = (d: ConflictDecision) => {
    setBusy(true);
    void api.transferResolveConflict(transfer.id, pending.id, d, all).finally(() => setBusy(false));
  };
  const side = (label: string, kind: string, size: number, modified: number | null) => (
    <div className="flex-1 rounded-lg border border-border p-3 text-sm">
      <p className="text-xs font-semibold tracking-wide text-muted uppercase">{label}</p>
      <p className="mt-1 flex items-center gap-2">
        {kind === "dir" ? <Folder className="size-4 text-primary" aria-hidden /> : <File className="size-4 text-muted" aria-hidden />}
        {kind === "dir" ? t("conflict.folder") : formatBytes(size, i18n.language)}
      </p>
      <p className="mt-0.5 text-xs text-muted">{formatDate(modified, i18n.language)}</p>
    </div>
  );
  return (
    <Dialog
      open
      modal
      size="lg"
      tone="warning"
      onOpenChange={() => undefined}
      title={t("conflict.title", { name })}
      description={t("conflict.body", { server: transfer.label })}
    >
      <p className="mb-3 truncate font-mono text-xs text-muted" title={c.destination} data-selectable data-conflict-path>
        {c.destination}
      </p>
      <div className="flex gap-3">
        {side(t("conflict.source"), c.sourceKind, Number(c.sourceSize), c.sourceModified)}
        {side(t("conflict.existing"), c.existingKind, Number(c.existingSize), c.existingModified)}
      </div>
      {!c.canOverwrite && <p className="mt-3 text-sm text-warning">{t("conflict.kindMismatch")}</p>}
      {c.remaining > 0 && (
        <label className="mt-4 flex items-center gap-2 text-sm">
          <input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} data-apply-all />
          {t("conflict.applyAll", { count: c.remaining })}
        </label>
      )}
      <div className="mt-5 flex flex-wrap justify-end gap-2">
        <Button variant="ghost" disabled={busy} onClick={() => answer("cancel")}>{t("conflict.cancelTransfer")}</Button>
        <Button disabled={busy} onClick={() => answer("rename")}>{t("conflict.rename", { name: c.suggestedName })}</Button>
        {c.canOverwrite && <Button variant="danger" disabled={busy} onClick={() => answer("overwrite")}>{t("conflict.overwrite")}</Button>}
        <Button variant="primary" autoFocus disabled={busy} onClick={() => answer("skip")}>{t("conflict.skip")}</Button>
      </div>
    </Dialog>
  );
}
