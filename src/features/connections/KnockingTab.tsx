import { ArrowDown, ArrowUp, Loader2, Plus, Radar, Trash2, TriangleAlert, X } from "lucide-react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { KnockProtocol } from "@/shared/ipc/bindings/KnockProtocol";
import type { KnockTestReport } from "@/shared/ipc/bindings/KnockTestReport";
import type { PortKnocking } from "@/shared/ipc/bindings/PortKnocking";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";
import { Field } from "@/shared/ui/Field";

const SELECT = "h-10 rounded-lg border border-control bg-surface px-3 text-sm";
export const KNOCK_MAX_STEPS = 16;
const PROTOCOLS: { value: KnockProtocol; label: string }[] = [
  { value: "tcp", label: "TCP" },
  { value: "udp", label: "UDP" },
];
const PORT_EXAMPLE = "7000";

/** Form state: numbers as text while typing. */
export interface KnockForm {
  enabled: boolean;
  steps: { port: string; protocol: KnockProtocol }[];
  delayMs: string;
  timeoutMs: string;
  retries: string;
  retryIntervalMs: string;
}

export function knockForm(k: PortKnocking | null | undefined): KnockForm {
  return {
    enabled: k?.enabled ?? false,
    steps: (k?.steps ?? []).map((s) => ({ port: String(s.port), protocol: s.protocol })),
    delayMs: String(k?.delayMs ?? 200),
    timeoutMs: String(k?.timeoutMs ?? 3000),
    retries: String(k?.retries ?? 2),
    retryIntervalMs: String(k?.retryIntervalMs ?? 2000),
  };
}

const num = (v: string) => (v.trim() === "" ? -1 : Number(v));

/** What is sent to the backend; `null` when never configured. */
export function knockInput(f: KnockForm): PortKnocking | null {
  if (!f.enabled && f.steps.length === 0) return null;
  return {
    enabled: f.enabled,
    steps: f.steps.map((s) => ({ port: Math.max(0, Math.min(65535, num(s.port))), protocol: s.protocol })),
    delayMs: Math.max(0, num(f.delayMs)),
    timeoutMs: Math.max(0, num(f.timeoutMs)),
    retries: Math.max(0, num(f.retries)),
    retryIntervalMs: Math.max(0, num(f.retryIntervalMs)),
  };
}

let testSeq = 0;

export function KnockingTab(props: {
  value: KnockForm;
  onChange: (f: KnockForm) => void;
  host: string;
  port: string;
  name: string;
  hasJump: boolean;
  fieldError: (name: string) => string | null;
}) {
  const { t } = useTranslation(["connections", "common"]);
  const { value: f, onChange, fieldError } = props;
  const [testing, setTesting] = useState(false);
  const [report, setReport] = useState<KnockTestReport | null>(null);
  const [attempt, setAttempt] = useState<[number, number] | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const testId = useRef("");

  const set = (patch: Partial<KnockForm>) => onChange({ ...f, ...patch });
  const setStep = (i: number, patch: Partial<KnockForm["steps"][number]>) =>
    set({ steps: f.steps.map((s, j) => (j === i ? { ...s, ...patch } : s)) });
  const move = (i: number, d: -1 | 1) => {
    const j = i + d;
    if (j < 0 || j >= f.steps.length) return;
    const copy = [...f.steps];
    [copy[i], copy[j]] = [copy[j]!, copy[i]!];
    set({ steps: copy });
  };
  const digits = (v: string) => v.replace(/\D/g, "");

  const test = async () => {
    const knocking = knockInput({ ...f, enabled: true });
    if (!knocking) return;
    testId.current = `knock-${++testSeq}`;
    const id = testId.current;
    setTesting(true);
    setReport(null);
    setError(null);
    setAttempt(null);
    const sub = await api.onProgress((p) => {
      if (p.attemptId === id && p.attempt) setAttempt([p.attempt[0], p.attempt[1]]);
    });
    try {
      const r = await api.knockTest(id, {
        host: props.host,
        port: Number(props.port) || 0,
        knocking,
        connectionLabel: props.name.trim() || undefined,
      });
      setReport(r);
    } catch (e) {
      setError(e as AppError);
    } finally {
      sub();
      setTesting(false);
    }
  };

  const stepsError = fieldError("knockSteps");

  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm text-muted">{t("knock.intro")}</p>
      <label className="flex items-center gap-2 text-sm font-medium">
        <input
          type="checkbox"
          className="size-4 accent-primary"
          checked={f.enabled}
          onChange={(e) => set({ enabled: e.target.checked, steps: e.target.checked && f.steps.length === 0 ? [{ port: "", protocol: "tcp" }] : f.steps })}
        />
        {t("knock.enable")}
      </label>
      {props.hasJump && f.enabled && (
        <p role="alert" className="flex items-center gap-2 text-xs font-medium text-warning">
          <TriangleAlert className="size-3.5 shrink-0" aria-hidden />
          {t("knock.withJump")}
        </p>
      )}

      <fieldset disabled={!f.enabled} className="flex flex-col gap-5 disabled:opacity-60">
        <div>
          <legend className="text-sm font-medium">{t("knock.sequence")}</legend>
          <p className="mb-2 text-xs text-muted">{t("knock.sequenceHint")}</p>
          <ol className="flex flex-col gap-1.5" aria-label={t("knock.sequence")}>
            {f.steps.map((s, i) => (
              <li key={i} className="flex items-center gap-2 rounded-lg border border-border px-3 py-2">
                <span className="w-6 text-right text-xs tabular-nums text-muted">{i + 1}.</span>
                <input
                  aria-label={t("knock.port", { n: i + 1 })}
                  inputMode="numeric"
                  className="h-9 w-28 rounded-lg border border-control bg-surface px-3 text-sm"
                  value={s.port}
                  placeholder={PORT_EXAMPLE}
                  onChange={(e) => setStep(i, { port: digits(e.target.value).slice(0, 5) })}
                />
                <select
                  aria-label={t("knock.protocol", { n: i + 1 })}
                  className={SELECT + " h-9"}
                  value={s.protocol}
                  onChange={(e) => setStep(i, { protocol: e.target.value as KnockProtocol })}
                >
                  {PROTOCOLS.map((p) => (
                    <option key={p.value} value={p.value}>{p.label}</option>
                  ))}
                </select>
                <span className="flex-1" />
                <button type="button" className="rounded p-1 text-muted hover:text-text disabled:opacity-30" disabled={i === 0} onClick={() => move(i, -1)} aria-label={t("form.moveUp")}>
                  <ArrowUp className="size-4" aria-hidden />
                </button>
                <button type="button" className="rounded p-1 text-muted hover:text-text disabled:opacity-30" disabled={i === f.steps.length - 1} onClick={() => move(i, 1)} aria-label={t("form.moveDown")}>
                  <ArrowDown className="size-4" aria-hidden />
                </button>
                <button type="button" className="rounded p-1 text-muted hover:text-danger" onClick={() => set({ steps: f.steps.filter((_, j) => j !== i) })} aria-label={t("knock.remove", { n: i + 1 })}>
                  <Trash2 className="size-4" aria-hidden />
                </button>
              </li>
            ))}
          </ol>
          <Button
            className="mt-2"
            icon={<Plus className="size-4" aria-hidden />}
            disabled={f.steps.length >= KNOCK_MAX_STEPS}
            onClick={() => set({ steps: [...f.steps, { port: "", protocol: "tcp" }] })}
          >
            {t("knock.add")}
          </Button>
          {stepsError && (
            <p role="alert" className="mt-1 text-xs font-medium text-danger">
              {stepsError}
            </p>
          )}
        </div>

        <div className="grid gap-4 md:grid-cols-2">
          <Field label={t("knock.delay")} hint={t("knock.delayHint")} inputMode="numeric" value={f.delayMs} onChange={(e) => set({ delayMs: digits(e.target.value) })} error={fieldError("knockDelayMs")} />
          <Field label={t("knock.timeout")} hint={t("knock.timeoutHint")} inputMode="numeric" value={f.timeoutMs} onChange={(e) => set({ timeoutMs: digits(e.target.value) })} error={fieldError("knockTimeoutMs")} />
          <Field label={t("knock.retries")} hint={t("knock.retriesHint")} inputMode="numeric" value={f.retries} onChange={(e) => set({ retries: digits(e.target.value) })} error={fieldError("knockRetries")} />
          <Field label={t("knock.retryInterval")} hint={t("knock.retryIntervalHint")} inputMode="numeric" value={f.retryIntervalMs} onChange={(e) => set({ retryIntervalMs: digits(e.target.value) })} error={fieldError("knockRetryIntervalMs")} />
        </div>

        <div className="flex flex-col gap-2 rounded-lg border border-border p-3">
          <div className="flex flex-wrap items-center gap-2">
            <Button
              icon={<Radar className="size-4" aria-hidden />}
              busy={testing}
              disabled={f.steps.length === 0 || !props.host.trim()}
              onClick={() => void test()}
            >
              {t("knock.test")}
            </Button>
            {testing && (
              <Button variant="ghost" icon={<X className="size-4" aria-hidden />} onClick={() => void api.knockTestCancel(testId.current)}>
                {t("common:actions.cancel")}
              </Button>
            )}
            <span className="text-xs text-muted">{t("knock.testHint", { host: props.host || "—", port: props.port || "22" })}</span>
          </div>
          <div aria-live="polite" className="text-sm">
            {testing && (
              <p className="flex items-center gap-2 text-muted">
                <Loader2 className="size-4 animate-spin" aria-hidden />
                {attempt ? t("knock.attempt", { n: attempt[0], of: attempt[1] }) : t("common:states.working")}
              </p>
            )}
            {report && (
              <p className={report.result === "port_open" ? "font-medium text-success" : report.result === "cancelled" ? "text-muted" : "font-medium text-danger"}>
                {t(`knock.result.${report.result}`, { attempts: report.attempts, ms: report.durationMs })}
              </p>
            )}
            {report?.result === "port_open" && <p className="text-xs text-muted">{t("knock.openNote")}</p>}
            <ErrorMessage error={error} />
          </div>
        </div>
      </fieldset>
      <p className="text-xs text-muted">{t("knock.privacy")}</p>
    </div>
  );
}
