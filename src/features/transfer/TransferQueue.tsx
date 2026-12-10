import { ArrowDownToLine, ArrowUpFromLine, CheckCircle2, CircleAlert, Copy, Info, RotateCw, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ItemResult } from "@/shared/ipc/bindings/ItemResult";
import type { TransferInfo } from "@/shared/ipc/bindings/TransferInfo";
import { api, toAppError } from "@/shared/ipc/client";
import { formatBytes, formatDuration } from "@/shared/format";
import { Dialog } from "@/shared/ui/Dialog";
import { useErrorText } from "@/shared/ui/ErrorMessage";
import { toast } from "@/shared/ui/toast";

import { isFinished, useTransfers } from "./transferStore";

const STATE_COLOR: Record<TransferInfo["state"], string> = {
  queued: "text-muted",
  running: "text-primary",
  waiting_conflict: "text-warning",
  completed: "text-success",
  partial: "text-warning",
  failed: "text-danger",
  cancelled: "text-muted",
  retrying: "text-warning",
  interrupted: "text-warning",
};

/** The queue under both panels (RF-FT-05..07, 13). */
export function TransferQueue() {
  const { t } = useTranslation("transfer");
  const transfers = useTransfers((s) => s.transfers);
  const remove = useTransfers((s) => s.remove);
  const [details, setDetails] = useState<TransferInfo | null>(null);
  const active = transfers.filter((x) => !isFinished(x));
  const newestFirst = [...transfers].reverse();
  return (
    <section className="flex h-56 shrink-0 flex-col rounded-xl border border-border bg-surface" aria-label={t("queue.title")} data-transfer-queue>
      <header className="flex h-10 shrink-0 items-center gap-2 border-b border-border px-3">
        <h2 className="text-xs font-semibold tracking-wide text-muted uppercase">{t("queue.title")}</h2>
        <span className="ml-auto" />
        {active.length > 0 && (
          <QueueButton icon={<X className="size-3.5" aria-hidden />} label={t("queue.cancelAll")} onClick={() => void api.transferCancelAll()} />
        )}
        {transfers.length > active.length && (
          <QueueButton
            icon={<Trash2 className="size-3.5" aria-hidden />}
            label={t("queue.clearFinished")}
            onClick={() => void api.transferDismiss(null).then(() => remove(null))}
          />
        )}
      </header>
      <ul className="min-h-0 flex-1 overflow-y-auto">
        {transfers.length === 0 && <li className="p-4 text-sm text-muted">{t("queue.empty")}</li>}
        {newestFirst.map((x) => (
          <TransferRow key={x.id} t={x} onDetails={() => setDetails(x)} onDismiss={() => void api.transferDismiss(x.id).then(() => remove(x.id))} />
        ))}
      </ul>
      {details && <ResultsDialog transfer={details} onClose={() => setDetails(null)} />}
    </section>
  );
}

function QueueButton({ icon, label, onClick }: { icon: React.ReactNode; label: string; onClick: () => void }) {
  return (
    <button type="button" className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-muted hover:bg-primary-subtle hover:text-text" onClick={onClick}>
      {icon}
      {label}
    </button>
  );
}

function TransferRow({ t: x, onDetails, onDismiss }: { t: TransferInfo; onDetails: () => void; onDismiss: () => void }) {
  const { t, i18n } = useTranslation("transfer");
  const errorText = useErrorText();
  const retry = () =>
    void api.transferRetry(x.id).catch((e: unknown) => toast({ tone: "error", title: t("queue.retry"), body: errorText(toAppError(e)) ?? undefined }));
  const finished = isFinished(x);
  const knownTotal = x.totalBytes > 0;
  const pct = knownTotal ? Math.min(100, Math.round((x.doneBytes / x.totalBytes) * 100)) : finished ? 100 : 0;
  const Dir = x.direction === "upload" ? ArrowUpFromLine : ArrowDownToLine;
  const name = x.names[0] ?? "";
  const more = x.names.length - 1;
  const problems = x.counts.failed + x.counts.excluded + x.counts.cancelled > 0;
  return (
    <li className="flex items-center gap-3 border-b border-border px-3 py-2 text-sm last:border-b-0" data-transfer-id={x.id} data-transfer-state={x.state}>
      <Dir className="size-4 shrink-0 text-muted" aria-label={t(`actions.${x.direction}`)} />
      <div className="min-w-0 flex-1">
        <p className="flex min-w-0 items-baseline gap-2">
          <span className="truncate font-medium" data-selectable>{name}</span>
          {more > 0 && <span className="shrink-0 text-xs text-muted">{t("queue.more", { count: more })}</span>}
          <span className="shrink-0 text-xs text-muted">{x.direction === "upload" ? t("queue.to") : t("queue.from")}</span>
          <span className="truncate text-xs font-medium" title={x.label}>{x.label}</span>
          {x.protocol === "scp" && (
            <span className="shrink-0 rounded bg-primary-subtle px-1.5 text-[10px] font-semibold tracking-wide text-primary" data-protocol="scp">
              {t("queue.protocol.scp")}
            </span>
          )}
        </p>
        {!finished ? (
          <div className="mt-1 flex items-center gap-2">
            <div
              className="h-1.5 flex-1 overflow-hidden rounded-full bg-primary-subtle"
              role="progressbar"
              aria-valuenow={knownTotal ? pct : undefined}
              aria-valuemin={0}
              aria-valuemax={100}
            >
              <div
                className={`h-full rounded-full transition-[width] duration-200 ${x.state === "retrying" ? "bg-warning" : "bg-primary"} ${knownTotal ? "" : "w-1/3 animate-pulse"}`}
                style={knownTotal ? { width: `${pct}%` } : undefined}
              />
            </div>
            <span className="w-10 text-right text-xs tabular-nums">{knownTotal ? `${pct} %` : ""}</span>
          </div>
        ) : null}
        <p className="mt-0.5 flex flex-wrap gap-x-3 text-xs text-muted">
          <span className={STATE_COLOR[x.state]}>{t(`queue.state.${x.state}`)}</span>
          {(x.attempt > 1 || x.state === "retrying") && (
            <span className="text-warning" data-attempt={x.attempt}>
              {t("queue.attempt", { attempt: x.state === "retrying" ? x.attempt + 1 : x.attempt, max: x.maxAttempts })}
            </span>
          )}
          {x.state === "retrying" && x.nextRetryAt !== null && <RetryCountdown at={x.nextRetryAt} />}
          <span className="tabular-nums">
            {knownTotal || finished
              ? `${formatBytes(x.doneBytes, i18n.language)} / ${formatBytes(x.totalBytes, i18n.language)}`
              : t("queue.unknownTotal", { done: formatBytes(x.doneBytes, i18n.language) })}
          </span>
          {(knownTotal || finished) && <span className="tabular-nums">{t("queue.files", { done: x.doneFiles, total: x.totalFiles })}</span>}
          {x.speed !== null && <span className="tabular-nums">{t("queue.speed", { speed: formatBytes(x.speed, i18n.language) })}</span>}
          {x.etaMs !== null && x.etaMs > 0 && <span className="tabular-nums">{t("queue.eta", { time: formatDuration(x.etaMs) })}</span>}
          {finished && problems && (
            <span>{t("queue.summary", { done: x.counts.done, skipped: x.counts.skipped, excluded: x.counts.excluded, failed: x.counts.failed })}</span>
          )}
          {x.error && <span className="text-danger">{errorText(x.error)}</span>}
          {!finished && x.current && <span className="max-w-72 truncate font-mono" title={x.current}>{x.current}</span>}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-1">
        {finished && x.state === "completed" && <CheckCircle2 className="size-4 text-success" aria-hidden />}
        {finished && x.state !== "completed" && x.state !== "cancelled" && <CircleAlert className="size-4 text-warning" aria-hidden />}
        {finished && (
          <IconBtn label={t("queue.details")} onClick={onDetails}>
            <Info className="size-4" aria-hidden />
          </IconBtn>
        )}
        {x.state === "interrupted" && (
          <IconBtn label={t("queue.resume")} onClick={retry}>
            <RotateCw className="size-4" aria-hidden />
          </IconBtn>
        )}
        {finished && x.state !== "interrupted" && (x.counts.failed > 0 || x.counts.cancelled > 0 || x.state === "failed") && (
          <IconBtn label={t("queue.retry")} onClick={retry}>
            <RotateCw className="size-4" aria-hidden />
          </IconBtn>
        )}
        {!finished ? (
          <IconBtn label={t("queue.cancel")} onClick={() => void api.transferCancel(x.id)}>
            <X className="size-4" aria-hidden />
          </IconBtn>
        ) : (
          <IconBtn label={t("queue.dismiss")} onClick={onDismiss}>
            <Trash2 className="size-4" aria-hidden />
          </IconBtn>
        )}
      </div>
    </li>
  );
}

function RetryCountdown({ at }: { at: number }) {
  const { t } = useTranslation("transfer");
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(id);
  }, []);
  return <span className="tabular-nums">{t("queue.retryIn", { s: Math.max(0, Math.ceil((at - now) / 1000)) })}</span>;
}

function IconBtn({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button type="button" className="rounded-md p-1.5 text-muted hover:bg-primary-subtle hover:text-text" aria-label={label} title={label} onClick={onClick}>
      {children}
    </button>
  );
}

const ORDER: Record<ItemResult["status"], number> = { failed: 0, cancelled: 1, excluded: 2, skipped: 3, done: 4 };

function ResultsDialog({ transfer, onClose }: { transfer: TransferInfo; onClose: () => void }) {
  const { t, i18n } = useTranslation(["transfer", "errors"]);
  const [items, setItems] = useState<ItemResult[] | null>(null);
  const [onlyProblems, setOnlyProblems] = useState(true);
  useEffect(() => {
    let alive = true;
    api.transferResults(transfer.id).then(
      (r) => alive && setItems(r),
      () => alive && setItems([]),
    );
    return () => {
      alive = false;
    };
  }, [transfer.id]);
  const shown = (items ?? []).filter((i) => !onlyProblems || i.status !== "done").sort((a, b) => ORDER[a.status] - ORDER[b.status]);
  const reason = (r: string | null) => {
    if (!r) return "";
    if (i18n.exists(`transfer:results.reason.${r}`)) return t(`results.reason.${r}`);
    if (i18n.exists(`errors:${r}`)) return t(`errors:${r}`);
    return r;
  };
  const copyReport = async () => {
    const all = [...(items ?? [])].sort((a, b) => ORDER[a.status] - ORDER[b.status]);
    const head = [
      `${t(`actions.${transfer.direction}`)} · ${transfer.label} · ${t(`queue.protocol.${transfer.protocol}`)}`,
      `${transfer.sourceDir} → ${transfer.destination}`,
      `${t(`queue.state.${transfer.state}`)} · ${t("queue.summary", { done: transfer.counts.done, skipped: transfer.counts.skipped, excluded: transfer.counts.excluded, failed: transfer.counts.failed })}`,
      "",
    ];
    const lines = all.map((i) => `${t(`results.status.${i.status}`)}\t${i.relative}${i.reason ? `\t${reason(i.reason)}` : ""}`);
    try {
      await api.clipboardWriteText([...head, ...lines].join("\n"));
      toast({ tone: "success", title: t("results.copied") });
    } catch {
      /* the clipboard may be unavailable */
    }
  };
  return (
    <Dialog open size="lg" onOpenChange={(o) => !o && onClose()} title={t("results.title")} description={`${transfer.names.join(", ")} · ${transfer.label}`}>
      <div className="mb-3 flex items-center justify-between gap-2">
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={onlyProblems} onChange={(e) => setOnlyProblems(e.target.checked)} />
          {t("results.onlyProblems")}
        </label>
        <button type="button" className="flex items-center gap-1 rounded-md px-2 py-1 text-sm text-muted hover:bg-primary-subtle hover:text-text" onClick={() => void copyReport()}>
          <Copy className="size-4" aria-hidden />
          {t("results.copyReport")}
        </button>
      </div>
      {shown.length === 0 ? (
        <p className="text-sm text-muted">{t("results.none")}</p>
      ) : (
        <ul className="max-h-96 overflow-y-auto rounded-lg border border-border text-sm" data-results>
          {shown.map((i) => (
            <li key={`${i.relative}-${i.status}`} className="grid grid-cols-[1fr_8rem] gap-2 border-b border-border px-3 py-1.5 last:border-b-0">
              <span className="truncate font-mono text-xs" title={i.relative} data-selectable>{i.relative}</span>
              <span className={`text-xs ${i.status === "failed" ? "text-danger" : i.status === "done" ? "text-success" : "text-muted"}`}>
                {t(`results.status.${i.status}`)}
              </span>
              {i.reason && <span className="col-span-2 -mt-1 text-xs text-muted">{reason(i.reason)}</span>}
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}
