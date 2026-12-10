import * as Tabs from "@radix-ui/react-tabs";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, FilePlus, FolderOpen, FolderPlus, Play, SquareTerminal, TriangleAlert, Upload } from "lucide-react";
import { useMemo, useState, type FormEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useData } from "@/app/dataStore";
import { useSettings } from "@/app/settingsStore";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { BulkRun } from "@/shared/ipc/bindings/BulkRun";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { ConflictPolicy } from "@/shared/ipc/bindings/ConflictPolicy";
import type { TransferProtocol } from "@/shared/ipc/bindings/TransferProtocol";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Card } from "@/shared/ui/Card";
import { Dialog } from "@/shared/ui/Dialog";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";
import { Field } from "@/shared/ui/Field";

import {
  checkCommand,
  DEFAULT_CONCURRENCY,
  DEFAULT_TIMEOUT_SECS,
  downloadFolders,
  label,
  MAX_CONCURRENCY,
  MAX_TIMEOUT_SECS,
  pathLines,
  resolveSelection,
  targetFlags,
} from "./bulk";
import { useBulk, type BulkTab } from "./bulkStore";
import { RunsList } from "./RunsList";
import { TargetSelector } from "./TargetSelector";

const SELECT = "h-10 rounded-lg border border-control bg-surface px-3 text-sm";
const TEXTAREA = "w-full rounded-lg border border-control bg-surface px-3 py-2 font-mono text-[13px] text-text placeholder:text-muted focus:border-primary focus:outline-none";
const POLICIES: ConflictPolicy[] = ["skip", "overwrite", "rename"];
const PROTOCOLS: { value: TransferProtocol; label: string }[] = [
  { value: "sftp", label: "SFTP" },
  { value: "scp", label: "SCP" },
];


export function BulkPage() {
  const { t } = useTranslation("bulk");
  const tab = useBulk((s) => s.tab);
  const setTab = useBulk((s) => s.setTab);
  const tabClass =
    "flex items-center gap-2 border-b-2 border-transparent px-3 py-2 text-sm text-muted data-[state=active]:border-primary data-[state=active]:font-medium data-[state=active]:text-primary";
  return (
    <div className="mx-auto flex max-w-7xl flex-col gap-6">
      <p className="text-sm text-muted">{t("intro")}</p>
      <div className="grid gap-6 xl:grid-cols-[24rem_1fr]">
        <Card title={t("selector.title")}>
          <TargetSelector />
        </Card>
        <Card>
          <Tabs.Root value={tab} onValueChange={(v) => setTab(v as BulkTab)}>
            <Tabs.List className="mb-5 flex flex-wrap gap-2 border-b border-border" aria-label={t("title")}>
              <Tabs.Trigger value="command" className={tabClass}>
                <SquareTerminal className="size-4" aria-hidden />
                {t("tabs.command")}
              </Tabs.Trigger>
              <Tabs.Trigger value="upload" className={tabClass}>
                <Upload className="size-4" aria-hidden />
                {t("tabs.upload")}
              </Tabs.Trigger>
              <Tabs.Trigger value="download" className={tabClass}>
                <Download className="size-4" aria-hidden />
                {t("tabs.download")}
              </Tabs.Trigger>
            </Tabs.List>
            <Tabs.Content value="command">
              <CommandForm />
            </Tabs.Content>
            <Tabs.Content value="upload">
              <UploadForm />
            </Tabs.Content>
            <Tabs.Content value="download">
              <DownloadForm />
            </Tabs.Content>
          </Tabs.Root>
        </Card>
      </div>
      <RunsList />
    </div>
  );
}

function useTargets() {
  const connections = useData((s) => s.connections);
  const groups = useData((s) => s.groups);
  const selection = useBulk((s) => s.selection);
  const targets = useMemo(() => resolveSelection(selection, connections), [selection, connections]);
  const flags = targets.map((c) => targetFlags(c, groups));
  return {
    targets,
    sensitive: flags.some((f) => f.sensitive),
    root: flags.some((f) => f.root),
  };
}

function Warning({ tone = "warning", children }: { tone?: "warning" | "danger" | "info"; children: ReactNode }) {
  const color = tone === "danger" ? "text-danger" : tone === "info" ? "text-muted" : "text-warning";
  return (
    <p className={`flex items-start gap-2 text-sm ${color}`}>
      <TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
      <span>{children}</span>
    </p>
  );
}

/** Servers of a confirmation dialog, with their own detail line. */
function TargetList({ targets, detail }: { targets: Connection[]; detail?: (c: Connection, i: number) => string }) {
  const { t } = useTranslation("bulk");
  return (
    <ul className="max-h-48 overflow-y-auto rounded-lg border border-border text-sm" aria-label={t("confirm.servers")}>
      {targets.map((c, i) => (
        <li key={c.id} className="flex flex-col border-b border-border px-3 py-1.5 last:border-b-0">
          <span>{label(c)}</span>
          {detail && <span className="font-mono text-xs break-all text-muted">{detail(c, i)}</span>}
        </li>
      ))}
    </ul>
  );
}

/** Typed number of servers, for risky runs. */
function TypedCount({ count, value, onChange }: { count: number; value: string; onChange: (v: string) => void }) {
  const { t } = useTranslation("bulk");
  return (
    <Field
      label={t("confirm.typeCount", { count })}
      inputMode="numeric"
      value={value}
      onChange={(e) => onChange(e.target.value.replace(/\D/g, ""))}
      autoComplete="off"
    />
  );
}

// ----- commands ----------------------------------------------------------------

function CommandForm() {
  const { t } = useTranslation(["bulk", "common"]);
  const command = useBulk((s) => s.commandDraft);
  const setCommand = useBulk((s) => s.setCommandDraft);
  const retryOf = useBulk((s) => s.retryOf);
  const [concurrency, setConcurrency] = useState(String(DEFAULT_CONCURRENCY));
  const [timeout, setTimeoutSecs] = useState(String(DEFAULT_TIMEOUT_SECS));
  const [confirming, setConfirming] = useState(false);
  const { targets } = useTargets();
  const check = checkCommand(command);
  const conc = Number(concurrency);
  const secs = Number(timeout);
  const concError = conc >= 1 && conc <= MAX_CONCURRENCY ? null : t("command.concurrencyRange", { max: MAX_CONCURRENCY });
  const timeoutError = secs >= 1 && secs <= MAX_TIMEOUT_SECS ? null : t("command.timeoutRange", { max: MAX_TIMEOUT_SECS });
  const ready = command.trim() !== "" && targets.length > 0 && !concError && !timeoutError;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (ready) setConfirming(true);
  };

  return (
    <form className="flex flex-col gap-4" onSubmit={submit} noValidate>
      <label className="flex flex-col gap-1.5 text-sm font-medium">
        {t("command.label")}
        <textarea
          className={TEXTAREA}
          rows={4}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          placeholder={t("command.placeholder")}
          value={command}
          onChange={(e) => setCommand(e.target.value)}
        />
        <span className="text-xs font-normal text-muted">{t("command.hint")}</span>
      </label>
      <div aria-live="polite" className="flex flex-col gap-1">
        {check.destructive && <Warning tone="danger">{t("command.destructive")}</Warning>}
        {check.privileged && <Warning>{t("command.privileged")}</Warning>}
        {check.secret && <Warning tone="info">{t("command.secret")}</Warning>}
      </div>
      <div className="grid gap-4 md:grid-cols-2">
        <Field label={t("command.concurrency")} hint={t("command.concurrencyHint")} inputMode="numeric" value={concurrency} onChange={(e) => setConcurrency(e.target.value.replace(/\D/g, ""))} error={concurrency ? concError : null} />
        <Field label={t("command.timeout")} hint={t("command.timeoutHint")} inputMode="numeric" value={timeout} onChange={(e) => setTimeoutSecs(e.target.value.replace(/\D/g, ""))} error={timeout ? timeoutError : null} />
      </div>
      {retryOf && <p className="text-xs text-muted">{t("command.retrying")}</p>}
      <div className="flex items-center gap-3">
        <Button type="submit" variant="primary" icon={<Play className="size-4" aria-hidden />} disabled={!ready}>
          {t("command.review", { count: targets.length })}
        </Button>
        {targets.length === 0 && <span className="text-xs text-muted">{t("selector.pickFirst")}</span>}
      </div>
      {confirming && (
        <ConfirmCommand
          command={command}
          concurrency={conc}
          timeoutSecs={secs}
          onClose={() => setConfirming(false)}
        />
      )}
    </form>
  );
}

function ConfirmCommand({ command, concurrency, timeoutSecs, onClose }: { command: string; concurrency: number; timeoutSecs: number; onClose: () => void }) {
  const { t } = useTranslation(["bulk", "common"]);
  const { targets, sensitive, root } = useTargets();
  const historyOn = useSettings((s) => s.settings?.commandHistoryEnabled ?? false);
  const retryOf = useBulk((s) => s.retryOf);
  const done = useBulk((s) => s.started);
  const check = checkCommand(command);
  const risky = check.destructive || check.privileged || sensitive || root;
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const confirmed = !risky || typed === String(targets.length);

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await api.bulkCommandStart({
        connectionIds: targets.map((c) => c.id),
        command,
        concurrency,
        timeoutSecs,
        confirmCount: risky ? Number(typed) : undefined,
        retryOf: retryOf ?? undefined,
      });
      done(r);
      onClose();
    } catch (e) {
      setError(e as AppError);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      size="lg"
      tone={check.destructive ? "danger" : risky ? "warning" : "default"}
      title={t("confirm.commandTitle", { count: targets.length })}
      description={t("confirm.commandIntro")}
      footer={
        <>
          <Button onClick={onClose} autoFocus>{t("common:actions.cancel")}</Button>
          <Button variant={check.destructive ? "danger" : "primary"} busy={busy} disabled={!confirmed} onClick={() => void run()}>
            {t("confirm.run", { count: targets.length })}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <div>
          <p className="mb-1 text-sm font-medium">{t("confirm.exactCommand")}</p>
          <pre className="max-h-40 overflow-auto rounded-lg border border-border bg-bg p-3 font-mono text-[13px] whitespace-pre-wrap break-all" data-selectable>
            {command}
          </pre>
        </div>
        <div className="flex flex-col gap-1">
          {check.destructive && <Warning tone="danger">{t("command.destructive")}</Warning>}
          {check.privileged && <Warning>{t("command.privileged")}</Warning>}
          {sensitive && <Warning>{t("confirm.sensitive")}</Warning>}
          {root && <Warning>{t("confirm.root")}</Warning>}
          <Warning tone="info">{t("confirm.asUser")}</Warning>
          <Warning tone="info">{historyOn ? (check.secret || command.startsWith(" ") ? t("confirm.historySkipped") : t("confirm.historyOn")) : t("confirm.historyOff")}</Warning>
        </div>
        <p className="text-sm text-muted">{t("confirm.limits", { concurrency, timeout: timeoutSecs })}</p>
        <TargetList targets={targets} />
        {risky && <TypedCount count={targets.length} value={typed} onChange={setTyped} />}
        <ErrorMessage error={error} />
      </div>
    </Dialog>
  );
}

// ----- transfers ---------------------------------------------------------------

function TransferOptions(props: {
  protocol: TransferProtocol;
  setProtocol: (p: TransferProtocol) => void;
  policy: ConflictPolicy;
  setPolicy: (p: ConflictPolicy) => void;
}) {
  const { t } = useTranslation("bulk");
  return (
    <div className="grid gap-4 md:grid-cols-2">
      <label className="flex flex-col gap-1.5 text-sm font-medium">
        {t("transfer.protocol")}
        <select className={SELECT} value={props.protocol} onChange={(e) => props.setProtocol(e.target.value as TransferProtocol)}>
          {PROTOCOLS.map((p) => (
            <option key={p.value} value={p.value}>{p.label}</option>
          ))}
        </select>
        <span className="text-xs font-normal text-muted">{t("transfer.protocolHint")}</span>
      </label>
      <label className="flex flex-col gap-1.5 text-sm font-medium">
        {t("transfer.conflicts")}
        <select className={SELECT} value={props.policy} onChange={(e) => props.setPolicy(e.target.value as ConflictPolicy)}>
          {POLICIES.map((p) => (
            <option key={p} value={p}>{t(`transfer.policy.${p}`)}</option>
          ))}
        </select>
        <span className="text-xs font-normal text-muted">{t(`transfer.policyHint.${props.policy}`)}</span>
      </label>
    </div>
  );
}

const abs = (p: string) => p.startsWith("/");

function UploadForm() {
  const { t } = useTranslation(["bulk", "common"]);
  const { targets } = useTargets();
  const [sources, setSources] = useState("");
  const [destination, setDestination] = useState("");
  const [overrides, setOverrides] = useState<Record<string, string>>({});
  const [perServer, setPerServer] = useState(false);
  const [protocol, setProtocol] = useState<TransferProtocol>("sftp");
  const [policy, setPolicy] = useState<ConflictPolicy>("skip");
  const [confirming, setConfirming] = useState(false);
  const paths = pathLines(sources);
  const badPath = paths.find((p) => !abs(p));
  const dest = (c: Connection) => (perServer && overrides[c.id]?.trim()) || destination.trim();
  const ready = targets.length > 0 && paths.length > 0 && !badPath && abs(destination.trim()) && targets.every((c) => abs(dest(c)));

  const add = async (directory: boolean) => {
    const picked = await openDialog({ multiple: true, directory, title: directory ? t("transfer.addFolders") : t("transfer.addFiles") }).catch(() => null);
    const list = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    if (list.length) setSources((s) => [...pathLines(s), ...list].join("\n"));
  };

  return (
    <form className="flex flex-col gap-4" onSubmit={(e) => (e.preventDefault(), ready && setConfirming(true))} noValidate>
      <label className="flex flex-col gap-1.5 text-sm font-medium">
        {t("transfer.localSources")}
        <textarea className={TEXTAREA} rows={4} spellCheck={false} placeholder={t("transfer.localPlaceholder")} value={sources} onChange={(e) => setSources(e.target.value)} />
        <span className="text-xs font-normal text-muted">{t("transfer.sourcesHint")}</span>
        {badPath && <span role="alert" className="text-xs text-danger">{t("transfer.notAbsolute", { path: badPath })}</span>}
      </label>
      <div className="flex flex-wrap gap-2">
        <Button icon={<FilePlus className="size-4" aria-hidden />} onClick={() => void add(false)}>{t("transfer.addFiles")}</Button>
        <Button icon={<FolderPlus className="size-4" aria-hidden />} onClick={() => void add(true)}>{t("transfer.addFolders")}</Button>
      </div>
      <Field label={t("transfer.remoteDestination")} placeholder={t("transfer.remotePlaceholder")} value={destination} onChange={(e) => setDestination(e.target.value)} spellCheck={false} />
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" className="size-4 accent-primary" checked={perServer} onChange={(e) => setPerServer(e.target.checked)} />
        {t("transfer.perServer")}
      </label>
      {perServer && (
        <div className="flex max-h-60 flex-col gap-2 overflow-y-auto rounded-lg border border-border p-3">
          {targets.length === 0 && <p className="text-sm text-muted">{t("selector.pickFirst")}</p>}
          {targets.map((c) => (
            <Field
              key={c.id}
              label={label(c)}
              placeholder={destination || t("transfer.remotePlaceholder")}
              value={overrides[c.id] ?? ""}
              onChange={(e) => setOverrides((o) => ({ ...o, [c.id]: e.target.value }))}
              spellCheck={false}
            />
          ))}
        </div>
      )}
      <TransferOptions protocol={protocol} setProtocol={setProtocol} policy={policy} setPolicy={setPolicy} />
      <div className="flex items-center gap-3">
        <Button type="submit" variant="primary" icon={<Upload className="size-4" aria-hidden />} disabled={!ready}>
          {t("transfer.reviewUpload", { count: targets.length })}
        </Button>
        {targets.length === 0 && <span className="text-xs text-muted">{t("selector.pickFirst")}</span>}
      </div>
      {confirming && (
        <ConfirmTransfer
          kind="upload"
          sources={paths}
          destinationOf={dest}
          protocol={protocol}
          policy={policy}
          onClose={() => setConfirming(false)}
          start={(ids, confirmCount) =>
            api.bulkUploadStart({
              connectionIds: ids,
              sources: paths,
              destination: destination.trim(),
              overrides: perServer ? Object.fromEntries(targets.map((c) => [c.id, dest(c)])) : undefined,
              protocol,
              conflictPolicy: policy,
              confirmCount,
            })
          }
        />
      )}
    </form>
  );
}

function DownloadForm() {
  const { t } = useTranslation(["bulk", "common"]);
  const { targets } = useTargets();
  const [sources, setSources] = useState("");
  const [base, setBase] = useState("");
  const [protocol, setProtocol] = useState<TransferProtocol>("sftp");
  const [policy, setPolicy] = useState<ConflictPolicy>("rename");
  const [confirming, setConfirming] = useState(false);
  const paths = pathLines(sources);
  const badPath = paths.find((p) => !abs(p));
  const folders = downloadFolders(base.trim(), targets);
  const ready = targets.length > 0 && paths.length > 0 && !badPath && abs(base.trim());

  const browse = async () => {
    const picked = await openDialog({ multiple: false, directory: true, title: t("transfer.localBase") }).catch(() => null);
    if (typeof picked === "string") setBase(picked);
  };

  return (
    <form className="flex flex-col gap-4" onSubmit={(e) => (e.preventDefault(), ready && setConfirming(true))} noValidate>
      <label className="flex flex-col gap-1.5 text-sm font-medium">
        {t("transfer.remoteSources")}
        <textarea className={TEXTAREA} rows={4} spellCheck={false} placeholder={t("transfer.remoteSourcesPlaceholder")} value={sources} onChange={(e) => setSources(e.target.value)} />
        <span className="text-xs font-normal text-muted">{t("transfer.remoteSourcesHint")}</span>
        {badPath && <span role="alert" className="text-xs text-danger">{t("transfer.notAbsolute", { path: badPath })}</span>}
      </label>
      <div className="flex items-end gap-2">
        <Field className="flex-1" label={t("transfer.localBase")} hint={t("transfer.localBaseHint")} value={base} onChange={(e) => setBase(e.target.value)} spellCheck={false} />
        <Button className="mb-6" icon={<FolderOpen className="size-4" aria-hidden />} onClick={() => void browse()}>{t("transfer.browse")}</Button>
      </div>
      {ready && (
        <div className="text-sm">
          <p className="mb-1 font-medium">{t("transfer.foldersPreview")}</p>
          <ul className="max-h-32 overflow-y-auto font-mono text-xs text-muted">
            {targets.map((c, i) => (
              <li key={c.id} className="break-all">{folders[i]}</li>
            ))}
          </ul>
        </div>
      )}
      <TransferOptions protocol={protocol} setProtocol={setProtocol} policy={policy} setPolicy={setPolicy} />
      <div className="flex items-center gap-3">
        <Button type="submit" variant="primary" icon={<Download className="size-4" aria-hidden />} disabled={!ready}>
          {t("transfer.reviewDownload", { count: targets.length })}
        </Button>
        {targets.length === 0 && <span className="text-xs text-muted">{t("selector.pickFirst")}</span>}
      </div>
      {confirming && (
        <ConfirmTransfer
          kind="download"
          sources={paths}
          destinationOf={(_, i) => folders[i] ?? ""}
          protocol={protocol}
          policy={policy}
          onClose={() => setConfirming(false)}
          start={(ids, confirmCount) =>
            api.bulkDownloadStart({ connectionIds: ids, sources: paths, localBase: base.trim(), protocol, conflictPolicy: policy, confirmCount })
          }
        />
      )}
    </form>
  );
}

function ConfirmTransfer(props: {
  kind: "upload" | "download";
  sources: string[];
  destinationOf: (c: Connection, i: number) => string;
  protocol: TransferProtocol;
  policy: ConflictPolicy;
  onClose: () => void;
  start: (ids: string[], confirmCount: number | undefined) => Promise<BulkRun>;
}) {
  const { t } = useTranslation(["bulk", "common"]);
  const { targets, sensitive, root } = useTargets();
  const done = useBulk((s) => s.started);
  const risky = sensitive || root;
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const confirmed = !risky || typed === String(targets.length);
  const overwrite = props.policy === "overwrite";

  const go = async () => {
    setBusy(true);
    setError(null);
    try {
      done(await props.start(targets.map((c) => c.id), risky ? Number(typed) : undefined));
      props.onClose();
    } catch (e) {
      setError(e as AppError);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && props.onClose()}
      size="lg"
      tone={overwrite || risky ? "warning" : "default"}
      title={t(props.kind === "upload" ? "confirm.uploadTitle" : "confirm.downloadTitle", { count: targets.length })}
      footer={
        <>
          <Button onClick={props.onClose} autoFocus>{t("common:actions.cancel")}</Button>
          <Button variant="primary" busy={busy} disabled={!confirmed} onClick={() => void go()}>
            {t(props.kind === "upload" ? "confirm.upload" : "confirm.download", { count: targets.length })}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <div>
          <p className="mb-1 text-sm font-medium">{t(props.kind === "upload" ? "confirm.localItems" : "confirm.remoteItems", { count: props.sources.length })}</p>
          <ul className="max-h-32 overflow-y-auto rounded-lg border border-border bg-bg p-2 font-mono text-xs break-all" data-selectable>
            {props.sources.map((s) => (
              <li key={s}>{s}</li>
            ))}
          </ul>
        </div>
        <p className="text-sm">
          {t("confirm.transferOptions", { protocol: props.protocol.toUpperCase(), policy: t(`transfer.policy.${props.policy}`) })}
        </p>
        <div className="flex flex-col gap-1">
          {overwrite && <Warning>{t("confirm.overwrite")}</Warning>}
          {sensitive && <Warning>{t("confirm.sensitive")}</Warning>}
          {root && <Warning>{t("confirm.root")}</Warning>}
          <Warning tone="info">{t("confirm.transferQueue")}</Warning>
        </div>
        <p className="text-sm font-medium">{t(props.kind === "upload" ? "confirm.destinations" : "confirm.localFolders")}</p>
        <TargetList targets={targets} detail={props.destinationOf} />
        {risky && <TypedCount count={targets.length} value={typed} onChange={setTyped} />}
        <ErrorMessage error={error} />
      </div>
    </Dialog>
  );
}
