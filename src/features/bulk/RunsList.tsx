import {
  Ban,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  CircleDashed,
  Download,
  Loader2,
  PlugZap,
  RotateCcw,
  SquareTerminal,
  Upload,
  X,
  XCircle,
} from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { useTransfers } from "@/features/transfer/transferStore";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { BulkItem } from "@/shared/ipc/bindings/BulkItem";
import type { BulkRun } from "@/shared/ipc/bindings/BulkRun";
import type { TransferInfo } from "@/shared/ipc/bindings/TransferInfo";
import { api } from "@/shared/ipc/client";
import { formatBytes, formatDate, formatDuration } from "@/shared/format";
import { Button } from "@/shared/ui/Button";
import { Card, EmptyState } from "@/shared/ui/Card";
import { Dialog } from "@/shared/ui/Dialog";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";

import { counts, isRunFinished, itemState, STATES, transferProgress, type ItemState } from "./bulk";
import { useBulk } from "./bulkStore";

const STATE_STYLE: Record<ItemState, string> = {
  pending: "text-muted",
  connecting: "text-info",
  running: "text-primary",
  completed: "text-success",
  failed: "text-danger",
  cancelled: "text-warning",
};

function StateIcon({ state }: { state: ItemState }) {
  const c = `size-4 shrink-0 ${STATE_STYLE[state]}`;
  if (state === "completed") return <CheckCircle2 className={c} aria-hidden />;
  if (state === "failed") return <XCircle className={c} aria-hidden />;
  if (state === "cancelled") return <Ban className={c} aria-hidden />;
  if (state === "connecting") return <PlugZap className={c} aria-hidden />;
  if (state === "running") return <Loader2 className={`${c} animate-spin`} aria-hidden />;
  return <CircleDashed className={c} aria-hidden />;
}

export function RunsList() {
  const { t } = useTranslation("bulk");
  const runs = useBulk((s) => s.runs);
  return (
    <Card title={t("runs.title")}>
      {runs.length === 0 ? (
        <EmptyState>{t("runs.empty")}</EmptyState>
      ) : (
        <div className="flex flex-col gap-4">
          {runs.map((r) => (
            <RunCard key={r.id} run={r} />
          ))}
        </div>
      )}
    </Card>
  );
}

const KIND_ICON = { command: SquareTerminal, upload: Upload, download: Download };

function RunCard({ run }: { run: BulkRun }) {
  const { t, i18n } = useTranslation(["bulk", "common"]);
  const lang = i18n.language;
  const transfers = useTransfers((s) => s.transfers);
  const prepareRetry = useBulk((s) => s.prepareRetry);
  const remove = useBulk((s) => s.remove);
  const [error, setError] = useState<AppError | null>(null);
  const [retrying, setRetrying] = useState(false);
  const c = counts(run, transfers);
  const finished = isRunFinished(run, transfers);
  const failed = run.items.filter((i) => ["failed", "cancelled"].includes(itemState(i, transfers)));
  const Icon = KIND_ICON[run.kind];
  const act = (p: Promise<unknown>) => p.catch((e: unknown) => setError(e as AppError));

  const retry = () => {
    if (run.kind === "command") {
      prepareRetry(run, failed.map((i) => i.connectionId));
      window.scrollTo({ top: 0, behavior: "smooth" });
      document.querySelector("main")?.scrollTo({ top: 0, behavior: "smooth" });
    } else {
      setRetrying(true);
    }
  };

  return (
    <article className="rounded-lg border border-border" aria-label={t(`runs.kind.${run.kind}`)} data-run={run.id}>
      <header className="flex flex-wrap items-center gap-3 border-b border-border px-4 py-3">
        <Icon className="size-4 text-primary" aria-hidden />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium">
            {t(`runs.kind.${run.kind}`)} · {t("runs.servers", { count: run.items.length })}
            {run.retryOf && <span className="text-muted"> · {t("runs.retry")}</span>}
          </p>
          <p className="truncate font-mono text-xs text-muted" title={run.command ?? run.sources.join(", ")}>
            {run.command ?? run.sources.join(", ")}
          </p>
        </div>
        <span className="text-xs text-muted">{formatDate(run.createdAt, lang)}</span>
        {!finished && (
          <Button variant="danger" icon={<X className="size-4" aria-hidden />} onClick={() => void act(api.bulkCancel(run.id))}>
            {t("runs.cancel")}
          </Button>
        )}
        {finished && failed.length > 0 && (
          <Button icon={<RotateCcw className="size-4" aria-hidden />} onClick={retry}>
            {t("runs.retryFailed", { count: failed.length })}
          </Button>
        )}
        {finished && (
          <Button variant="ghost" onClick={() => void act(api.bulkRunDismiss(run.id).then(() => remove(run.id)))}>
            {t("runs.dismiss")}
          </Button>
        )}
      </header>
      <ul className="flex flex-wrap gap-2 px-4 py-2" aria-label={t("runs.overview")}>
        {STATES.map((s) => (
          <li key={s} className={`flex items-center gap-1.5 rounded-full border border-border px-2.5 py-0.5 text-xs ${c[s] ? "" : "opacity-50"}`} data-state={s}>
            <StateIcon state={s} />
            <span>{t(`state.${s}`)}</span>
            <span className="font-semibold tabular-nums">{c[s]}</span>
          </li>
        ))}
      </ul>
      {finished && run.items.length > 1 && (
        <p className="px-4 pb-2 text-xs text-muted">{t("runs.noGlobal", { ok: c.completed, total: run.items.length })}</p>
      )}
      <ul className="border-t border-border">
        {run.items.map((i) => (
          <ItemRow key={i.connectionId} run={run} item={i} transfers={transfers} />
        ))}
      </ul>
      {error && (
        <div className="px-4 py-2">
          <ErrorMessage error={error} />
        </div>
      )}
      {retrying && (
        <Dialog
          open
          onOpenChange={(o) => !o && setRetrying(false)}
          tone="warning"
          title={t("runs.retryTitle", { count: failed.length })}
          footer={
            <>
              <Button onClick={() => setRetrying(false)} autoFocus>{t("common:actions.cancel")}</Button>
              <Button
                variant="primary"
                onClick={() => {
                  setRetrying(false);
                  void act(api.bulkRetryTransfers(run.id).then((r) => useBulk.getState().apply(r)));
                }}
              >
                {t("runs.retryConfirm")}
              </Button>
            </>
          }
        >
          <p className="mb-2 text-sm">{t("runs.retryBody")}</p>
          <ul className="max-h-40 overflow-y-auto text-sm">
            {failed.map((i) => (
              <li key={i.connectionId}>{i.label}</li>
            ))}
          </ul>
        </Dialog>
      )}
    </article>
  );
}

function ItemRow({ run, item, transfers }: { run: BulkRun; item: BulkItem; transfers: TransferInfo[] }) {
  const { t, i18n } = useTranslation("bulk");
  const lang = i18n.language;
  const [open, setOpen] = useState(false);
  const state = itemState(item, transfers);
  const duration = item.startedAt && item.finishedAt ? item.finishedAt - item.startedAt : null;
  const progress = run.kind === "command" ? null : transferProgress(item, transfers);
  const transferError = transfers.find((x) => item.transferIds.includes(x.id) && x.error)?.error ?? null;
  const hasOutput = item.stdout !== "" || item.stderr !== "";
  const expandable = run.kind === "command" ? hasOutput || state !== "pending" : !!item.destination;
  return (
    <li className="border-b border-border last:border-b-0" data-server={item.label} data-state={state}>
      <div className="flex flex-wrap items-center gap-3 px-4 py-2 text-sm">
        <button
          type="button"
          className="rounded p-0.5 text-muted hover:text-text disabled:opacity-30"
          onClick={() => setOpen(!open)}
          disabled={!expandable}
          aria-expanded={open}
          aria-label={open ? t("runs.hideDetails", { name: item.label }) : t("runs.showDetails", { name: item.label })}
        >
          {open ? <ChevronDown className="size-4" aria-hidden /> : <ChevronRight className="size-4" aria-hidden />}
        </button>
        <StateIcon state={state} />
        <span className="min-w-0 flex-1 truncate">{item.label}</span>
        <span className={`text-xs font-medium ${STATE_STYLE[state]}`}>{t(`state.${state}`)}</span>
        {run.kind === "command" && item.exitCode !== null && (
          <span className="text-xs tabular-nums text-muted">{t("runs.exitCode", { code: item.exitCode })}</span>
        )}
        {run.kind === "command" && item.exitSignal && <span className="text-xs text-muted">{t("runs.signal", { signal: item.exitSignal })}</span>}
        {item.timedOut && <span className="text-xs text-danger">{t("runs.timedOut")}</span>}
        {progress && progress.percent !== null && (
          <span className="flex items-center gap-2 text-xs tabular-nums text-muted">
            <span className="h-1.5 w-24 overflow-hidden rounded-full bg-primary-subtle" role="progressbar" aria-valuenow={progress.percent} aria-valuemin={0} aria-valuemax={100} aria-label={item.label}>
              <span className="block h-full bg-primary" style={{ width: `${progress.percent}%` }} />
            </span>
            {progress.percent}%{state === "running" && progress.speed > 0 ? ` · ${formatBytes(progress.speed, lang)}/s` : ""}
          </span>
        )}
        {duration !== null && (
          <span className="text-xs tabular-nums text-muted">
            {duration < 60_000 ? t("runs.seconds", { n: new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }).format(duration / 1000) }) : formatDuration(duration)}
          </span>
        )}
      </div>
      {(item.error || (state === "failed" && transferError)) && (
        <div className="px-11 pb-2">
          <ErrorMessage error={item.error ?? transferError} />
        </div>
      )}
      {open && (
        <div className="flex flex-col gap-2 px-11 pb-3">
          {item.destination && (
            <p className="text-xs text-muted">
              {t(run.kind === "download" ? "runs.localFolder" : "runs.remoteFolder")}: <code className="font-mono break-all" data-selectable>{item.destination}</code>
            </p>
          )}
          {run.kind === "command" && (
            <>
              <Output title={t("runs.stdout")} text={item.stdout} truncated={item.stdoutTruncated} />
              <Output title={t("runs.stderr")} text={item.stderr} truncated={item.stderrTruncated} tone="danger" />
            </>
          )}
        </div>
      )}
    </li>
  );
}

function Output({ title, text, truncated, tone }: { title: string; text: string; truncated: boolean; tone?: "danger" }) {
  const { t } = useTranslation("bulk");
  return (
    <section>
      <h4 className={`mb-1 text-xs font-medium ${tone === "danger" ? "text-danger" : "text-muted"}`}>{title}</h4>
      <pre className="max-h-64 overflow-auto rounded-lg border border-border bg-bg p-2 font-mono text-xs whitespace-pre-wrap break-all" data-selectable aria-label={title}>
        {text || t("runs.noOutput")}
      </pre>
      {truncated && <p className="mt-1 text-xs text-warning">{t("runs.truncated")}</p>}
    </section>
  );
}
