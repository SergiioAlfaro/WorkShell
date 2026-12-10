import { AlertTriangle, CheckCircle2, CircleDashed, FileCode2, Loader2, MinusCircle, ShieldAlert, XCircle } from "lucide-react";
import { useEffect, useMemo, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import { useData } from "@/app/dataStore";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { Group } from "@/shared/ipc/bindings/Group";
import type { ImportPreviewView } from "@/shared/ipc/bindings/ImportPreviewView";
import type { ImportResult } from "@/shared/ipc/bindings/ImportResult";
import type { ImportWarning } from "@/shared/ipc/bindings/ImportWarning";
import type { ProgressEvent } from "@/shared/ipc/bindings/ProgressEvent";
import type { TestReport } from "@/shared/ipc/bindings/TestReport";
import type { TFunction } from "i18next";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";
import { Field } from "@/shared/ui/Field";
import { GROUP_COLORS } from "@/shared/ui/groupColors";

export const target = (c: Connection) => `${c.username}@${c.host}:${c.port}`;
const SELECT = "h-10 rounded-lg border border-control bg-surface px-3 text-sm";

// ----- groups ---------------------------------------------------------------

export function GroupDialog({ group, onClose }: { group?: Group; onClose: () => void }) {
  const { t } = useTranslation(["connections", "common"]);
  const refresh = useData((s) => s.refresh);
  const [name, setName] = useState(group?.name ?? "");
  const [description, setDescription] = useState(group?.description ?? "");
  const [color, setColor] = useState(group?.color ?? "violet");
  const [sensitive, setSensitive] = useState(group?.isSensitive ?? false);
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await api.groupSave(group?.id ?? null, { name, description, color, isSensitive: sensitive });
      await refresh();
      onClose();
    } catch (err) {
      setError(err as AppError);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      size="sm"
      title={group ? t("groups.edit") : t("groups.new")}
      footer={
        <>
          <Button onClick={onClose}>{t("common:actions.cancel")}</Button>
          <Button type="submit" form="group-form" variant="primary" busy={busy}>{t("common:actions.save")}</Button>
        </>
      }
    >
      <form id="group-form" onSubmit={submit} className="flex flex-col gap-4" noValidate>
        <Field label={t("groups.name")} value={name} onChange={(e) => setName(e.target.value)} autoFocus />
        <Field label={t("groups.description")} value={description} onChange={(e) => setDescription(e.target.value)} />
        <fieldset>
          <legend className="mb-2 text-sm font-medium">{t("groups.color")}</legend>
          <div className="flex flex-wrap gap-2" role="radiogroup">
            {Object.entries(GROUP_COLORS).map(([id, hex]) => (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={color === id}
                aria-label={t(`groups.colors.${id}`)}
                title={t(`groups.colors.${id}`)}
                onClick={() => setColor(id)}
                className={`size-8 rounded-full ring-offset-2 ring-offset-surface-raised ${color === id ? "ring-2 ring-text" : ""}`}
                style={{ background: hex }}
              />
            ))}
          </div>
        </fieldset>
        <label className="flex items-start gap-2 text-sm">
          <input type="checkbox" className="mt-0.5 size-4 accent-primary" checked={sensitive} onChange={(e) => setSensitive(e.target.checked)} />
          <span>
            <span className="font-medium">{t("groups.sensitive")}</span>
            <span className="mt-0.5 block text-xs text-muted">{t("groups.sensitiveHint")}</span>
          </span>
        </label>
        <ErrorMessage error={error} />
      </form>
    </Dialog>
  );
}

// ----- delete / duplicate ---------------------------------------------------

export function DeleteDialog({ connection, onClose, onDeleted }: { connection: Connection; onClose: () => void; onDeleted: () => void }) {
  const { t } = useTranslation(["connections", "common"]);
  const group = useData((s) => s.groups.find((g) => g.id === connection.groupId));
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);
  const needsName = !!group?.isSensitive;
  const usedBy = error?.code === "CONNECTION_IN_USE_AS_JUMP" ? ((error.details?.["usedBy"] as string[]) ?? []) : null;

  const confirm = async () => {
    setBusy(true);
    try {
      await api.connectionDelete(connection.id, needsName ? typed : null);
      onDeleted();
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
      size="sm"
      tone="danger"
      title={t("delete.title")}
      description={t("delete.body", { name: connection.name, target: target(connection) })}
      footer={
        <>
          <Button variant="primary" autoFocus onClick={onClose}>{t("common:actions.cancel")}</Button>
          <Button variant="danger" busy={busy} disabled={needsName && typed !== connection.name} onClick={() => void confirm()}>
            {t("delete.confirm")}
          </Button>
        </>
      }
    >
      {needsName && (
        <div className="flex flex-col gap-2">
          <p className="flex items-center gap-2 text-sm font-medium text-danger">
            <ShieldAlert className="size-4" aria-hidden />
            {t("delete.sensitive", { group: group?.name })}
          </p>
          <Field label={connection.name} value={typed} onChange={(e) => setTyped(e.target.value)} autoComplete="off" spellCheck={false} />
        </div>
      )}
      {usedBy ? <p role="alert" className="text-sm text-danger">{t("delete.inUse", { names: usedBy.join(", ") })}</p> : <ErrorMessage error={error} />}
    </Dialog>
  );
}

export function DuplicateDialog({ connection, onClose, onDone }: { connection: Connection; onClose: () => void; onDone: (c: Connection) => void }) {
  const { t } = useTranslation(["connections", "common"]);
  const [name, setName] = useState(t("duplicate.suffix", { name: connection.name }));
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      onDone(await api.connectionDuplicate(connection.id, name));
    } catch (err) {
      setError(err as AppError);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      size="sm"
      title={t("duplicate.title")}
      footer={
        <>
          <Button onClick={onClose}>{t("common:actions.cancel")}</Button>
          <Button type="submit" form="dup-form" variant="primary" busy={busy}>{t("duplicate.confirm")}</Button>
        </>
      }
    >
      <form id="dup-form" onSubmit={submit} className="flex flex-col gap-3" noValidate>
        <Field label={t("duplicate.name")} value={name} onChange={(e) => setName(e.target.value)} autoFocus />
        <ErrorMessage error={error} />
      </form>
    </Dialog>
  );
}

// ----- test -------------------------------------------------------------------

const STEP_ORDER = ["resolve", "knock", "tcp", "jump", "host_key", "auth", "sftp", "scp"];

function StepIcon({ status }: { status: string | undefined }) {
  if (status === "ok") return <CheckCircle2 className="size-4 text-success" aria-hidden />;
  if (status === "failed") return <XCircle className="size-4 text-danger" aria-hidden />;
  if (status === "unavailable") return <MinusCircle className="size-4 text-warning" aria-hidden />;
  if (status === "running") return <Loader2 className="size-4 animate-spin text-primary" aria-hidden />;
  return <CircleDashed className="size-4 text-muted" aria-hidden />;
}

let testSeq = 0;

export function TestDialog({ connection, onClose }: { connection: Connection; onClose: () => void }) {
  const { t } = useTranslation(["connections", "common"]);
  const [run, setRun] = useState(() => ++testSeq);
  const attemptId = `test-${connection.id}-${run}`;
  const [steps, setSteps] = useState<ProgressEvent[]>([]);
  const [report, setReport] = useState<TestReport | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  const again = () => {
    setSteps([]);
    setReport(null);
    setError(null);
    setRun(++testSeq);
  };

  useEffect(() => {
    const sub = api.onProgress((p) => p.attemptId === attemptId && setSteps((s) => [...s, p]));
    void sub.then(() => api.connectionTest(connection.id, attemptId).then(setReport, (e) => setError(e as AppError)));
    return () => void sub.then((u) => u());
  }, [attemptId, connection.id]);

  // Latest status per (hop, step), in protocol order, hops in order of appearance.
  const rows = useMemo(() => {
    const latest = new Map<string, ProgressEvent>();
    for (const s of steps) latest.set(`${s.hop}\u0000${s.step}`, s);
    const hops = [...new Set(steps.map((s) => s.hop))];
    return hops.flatMap((hop) =>
      STEP_ORDER.map((step) => latest.get(`${hop}\u0000${step}`)).filter((x): x is ProgressEvent => !!x),
    );
  }, [steps]);
  const multiHop = new Set(rows.map((r) => r.hop)).size > 1;

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={t("test.title", { name: connection.name })}
      description={target(connection)}
      footer={
        <>
          <Button onClick={again} disabled={!report && !error}>{t("test.again")}</Button>
          <Button variant="primary" onClick={onClose}>{t("common:actions.close")}</Button>
        </>
      }
    >
      <ol className="flex flex-col gap-2" aria-live="polite">
        {rows.map((r) => (
          <li key={`${r.hop}-${r.step}`} className="flex items-center gap-3 text-sm">
            <StepIcon status={r.status} />
            <span className="flex-1">
              {t(`test.steps.${r.step}`)}
              {multiHop && <span className="text-muted"> · {r.hop}</span>}
            </span>
            {r.status === "unavailable" && <span className="text-xs text-warning">{t("test.unavailable")}</span>}
          </li>
        ))}
        {!report && !error && rows.length === 0 && (
          <li className="flex items-center gap-3 text-sm text-muted">
            <Loader2 className="size-4 animate-spin" aria-hidden />
            {t("common:states.working")}
          </li>
        )}
      </ol>
      {report && (
        <div className="mt-5 flex flex-col gap-3 border-t border-border pt-4 text-sm">
          {report.success ? (
            <p className="flex items-center gap-2 font-medium text-success">
              <CheckCircle2 className="size-4" aria-hidden />
              {t("test.success")} <span className="font-normal text-muted">{t("test.duration", { ms: report.durationMs })}</span>
            </p>
          ) : (
            <>
              <p className="flex items-center gap-2 font-medium text-danger">
                <XCircle className="size-4" aria-hidden />
                {t("test.failed")}
              </p>
              <ErrorMessage error={report.error} />
            </>
          )}
          {report.hostKeyFingerprint && (
            <p>
              <span className="text-muted">{t("test.fingerprint")}: </span>
              <code className="font-mono text-[13px] break-all" data-selectable>{report.hostKeyFingerprint}</code>
            </p>
          )}
          {report.authMethod && (
            <p>
              <span className="text-muted">{t("test.method")}: </span>
              {t(`auth.${report.authMethod}`)}
            </p>
          )}
        </div>
      )}
      <ErrorMessage error={error} />
    </Dialog>
  );
}

// ----- import -----------------------------------------------------------------

export function warningText(t: TFunction<["connections", "common"]>, w: ImportWarning): string {
  switch (w.kind) {
    case "unsupported":
      return t("import.warning.unsupported", { directive: w.directive, location: w.location });
    case "matchIgnored":
      return t("import.warning.matchIgnored", { location: w.location });
    case "proxyUnsupported":
      return t("import.warning.proxyUnsupported", { value: w.value });
    case "extraIdentityFiles":
      return t("import.warning.extraIdentityFiles", { count: w.count });
    case "unexpandedToken":
      return t("import.warning.unexpandedToken", { value: w.value });
    case "invalidValue":
      return t("import.warning.invalidValue", { directive: w.directive, value: w.value });
  }
}

export function ImportDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation(["connections", "common"]);
  const groups = useData((s) => s.groups);
  const refresh = useData((s) => s.refresh);
  const [preview, setPreview] = useState<ImportPreviewView | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [groupId, setGroupId] = useState("");
  const [result, setResult] = useState<ImportResult | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.sshConfigPreview().then(
      (p) => {
        setPreview(p);
        setSelected(new Set(p.candidates.filter((c) => !c.alreadyExists).map((c) => c.candidate.alias)));
      },
      (e) => setError(e as AppError),
    );
  }, []);

  const toggle = (alias: string) =>
    setSelected((s) => {
      const n = new Set(s);
      if (n.has(alias)) n.delete(alias);
      else n.add(alias);
      return n;
    });

  const submit = async () => {
    setBusy(true);
    try {
      setResult(await api.sshConfigImport([...selected], groupId || null));
      await refresh();
    } catch (e) {
      setError(e as AppError);
    } finally {
      setBusy(false);
    }
  };

  const footer = result ? (
    <Button variant="primary" onClick={onClose}>{t("common:actions.close")}</Button>
  ) : (
    <>
      <Button onClick={onClose}>{t("common:actions.cancel")}</Button>
      <Button variant="primary" busy={busy} disabled={selected.size === 0} onClick={() => void submit()}>
        {t("import.submit", { count: selected.size })}
      </Button>
    </>
  );

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} size="lg" title={t("import.title")} description={t("import.readOnly")} footer={footer}>
      <ErrorMessage error={error} />
      {!preview && !error && <p className="text-sm text-muted">{t("import.loading")}</p>}
      {preview && !preview.found && <p className="text-sm">{t("import.notFound")}</p>}
      {preview && preview.found && preview.candidates.length === 0 && <p className="text-sm">{t("import.nothing")}</p>}

      {result ? (
        <div className="flex flex-col gap-2 text-sm">
          <p className="flex items-center gap-2 font-medium text-success">
            <CheckCircle2 className="size-4" aria-hidden />
            {t("import.done", { count: result.created.length })}
          </p>
          {result.skipped.map((s) => (
            <p key={s.alias} className="text-warning">{t("import.skipped", { alias: s.alias, reason: s.reason })}</p>
          ))}
          {result.unresolvedJumps.length > 0 && <p className="text-warning">{t("import.unresolvedJumps", { aliases: result.unresolvedJumps.join(", ") })}</p>}
        </div>
      ) : (
        preview &&
        preview.candidates.length > 0 && (
          <div className="flex flex-col gap-4">
            <div className="flex items-center justify-between gap-4">
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  className="size-4 accent-primary"
                  checked={selected.size === preview.candidates.length}
                  onChange={(e) => setSelected(new Set(e.target.checked ? preview.candidates.map((c) => c.candidate.alias) : []))}
                />
                {t("import.selectAll")}
              </label>
              <label className="flex items-center gap-2 text-sm">
                {t("import.group")}
                <select className={SELECT} value={groupId} onChange={(e) => setGroupId(e.target.value)}>
                  <option value="">{t("form.noGroup")}</option>
                  {groups.map((g) => (
                    <option key={g.id} value={g.id}>{g.name}</option>
                  ))}
                </select>
              </label>
            </div>
            <ul className="flex flex-col divide-y divide-border rounded-lg border border-border">
              {preview.candidates.map(({ candidate: c, alreadyExists }) => (
                <li key={c.alias} className="flex items-start gap-3 p-3">
                  <input type="checkbox" className="mt-1 size-4 accent-primary" checked={selected.has(c.alias)} onChange={() => toggle(c.alias)} aria-label={c.alias} />
                  <div className="min-w-0 flex-1 text-sm">
                    <p className="font-medium">
                      {c.alias}
                      {alreadyExists && <span className="ml-2 rounded-full bg-primary-subtle px-2 py-0.5 text-xs font-normal text-primary">{t("import.exists")}</span>}
                    </p>
                    <p className="font-mono text-xs text-muted">
                      {(c.user ?? "") + (c.user ? "@" : "") + c.hostName + ":" + c.port}
                      {c.proxyJump ? ` ⇢ ${c.proxyJump}` : ""}
                      {c.identityFile ? ` · ${c.identityFile}` : ""}
                    </p>
                    {c.warnings.map((w, i) => (
                      <p key={i} className="mt-1 flex items-center gap-1.5 text-xs text-warning">
                        <AlertTriangle className="size-3" aria-hidden />
                        {warningText(t, w)}
                      </p>
                    ))}
                  </div>
                </li>
              ))}
            </ul>
            {(preview.warnings.length > 0 || preview.filesRead.length > 1) && (
              <details className="text-xs text-muted">
                <summary className="cursor-pointer">{t("import.fileWarnings")}</summary>
                <ul className="mt-2 flex flex-col gap-1">
                  {preview.warnings.map((w, i) => (
                    <li key={i}>{warningText(t, w)}</li>
                  ))}
                  {preview.filesRead.map((f) => (
                    <li key={f} className="flex items-center gap-1.5">
                      <FileCode2 className="size-3" aria-hidden />
                      {f}
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </div>
        )
      )}
    </Dialog>
  );
}
