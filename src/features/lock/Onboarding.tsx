import { ChevronRight, Database, KeyRound, Languages, ShieldCheck, TriangleAlert } from "lucide-react";
import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import { useAppStore } from "@/app/store";
import { LANGUAGES, isAvailable, resolveLanguage } from "@/i18n";
import { useUpdatePrefs } from "@/shared/hooks/usePrefs";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";
import { PasswordField } from "@/shared/ui/Field";
import { StrengthMeter } from "@/shared/ui/StrengthMeter";

import { LockLayout } from "./LockLayout";

const TOTAL = 3;

/** First run: welcome → how encryption works → create master password. */
export function Onboarding() {
  const [step, setStep] = useState(1);
  return (
    <LockLayout wide>
      <StepIndicator step={step} />
      {step === 1 && <Welcome onNext={() => setStep(2)} />}
      {step === 2 && <Explain onBack={() => setStep(1)} onNext={() => setStep(3)} />}
      {step === 3 && <CreatePassword onBack={() => setStep(2)} />}
    </LockLayout>
  );
}

function StepIndicator({ step }: { step: number }) {
  const { t } = useTranslation("lock");
  return (
    <div className="mb-6 flex items-center justify-between">
      <span className="text-xs font-medium text-muted">{t("welcome.steps", { current: step, total: TOTAL })}</span>
      <div className="flex gap-1.5" aria-hidden>
        {Array.from({ length: TOTAL }, (_, i) => (
          <span key={i} className={`h-1.5 w-8 rounded-full ${i < step ? "bg-primary" : "bg-border"}`} />
        ))}
      </div>
    </div>
  );
}

function Welcome({ onNext }: { onNext: () => void }) {
  const { t } = useTranslation(["lock", "common", "settings"]);
  const language = useAppStore((s) => s.prefs.language);
  const update = useUpdatePrefs();
  const current = resolveLanguage(language);
  return (
    <div className="flex flex-col gap-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">{t("welcome.title")}</h1>
        <p className="mt-2 text-muted">{t("welcome.body")}</p>
      </div>
      <label className="flex flex-col gap-1.5 text-sm font-medium">
        <span className="flex items-center gap-2">
          <Languages className="size-4 text-primary" aria-hidden />
          {t("welcome.language")}
        </span>
        <select
          className="h-10 rounded-lg border border-control bg-surface px-3 text-sm"
          value={current}
          onChange={(e) => update({ language: e.target.value })}
        >
          {LANGUAGES.map((l) => (
            <option key={l.code} value={l.code} disabled={!isAvailable(l.code)}>
              {isAvailable(l.code) ? l.name : t("settings:general.languageSoon", { name: l.name })}
            </option>
          ))}
        </select>
      </label>
      <div className="flex justify-end">
        <Button variant="primary" onClick={onNext} autoFocus>
          {t("common:actions.continue")}
        </Button>
      </div>
    </div>
  );
}

function Explain({ onBack, onNext }: { onBack: () => void; onNext: () => void }) {
  const { t } = useTranslation(["lock", "common"]);
  return (
    <div className="flex flex-col gap-5">
      <h1 className="flex items-center gap-2 text-2xl font-semibold tracking-tight">
        <ShieldCheck className="size-6 text-primary" aria-hidden />
        {t("explain.title")}
      </h1>
      <div className="flex items-center justify-center gap-3 rounded-lg bg-primary-subtle p-4 text-primary" aria-hidden>
        <KeyRound className="size-6" />
        <ChevronRight className="size-4 opacity-60" />
        <ShieldCheck className="size-6" />
        <ChevronRight className="size-4 opacity-60" />
        <Database className="size-6" />
      </div>
      <p>{t("explain.p1")}</p>
      <p>{t("explain.p2")}</p>
      <div className="rounded-lg border border-warning/50 bg-warning/10 p-4 text-sm">
        <p className="flex items-center gap-2 font-semibold text-warning">
          <TriangleAlert className="size-4" aria-hidden />
          {t("explain.warningTitle")}
        </p>
        <p className="mt-1">{t("explain.warning")}</p>
      </div>
      <p className="text-sm text-muted">{t("explain.tip")}</p>
      <div className="flex justify-between">
        <Button variant="ghost" onClick={onBack}>{t("common:actions.back")}</Button>
        <Button variant="primary" onClick={onNext} autoFocus>{t("common:actions.continue")}</Button>
      </div>
    </div>
  );
}

function CreatePassword({ onBack }: { onBack: () => void }) {
  const { t } = useTranslation(["lock", "common"]);
  const setPhase = useAppStore((s) => s.setPhase);
  const [password, setPassword] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [ack, setAck] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const mismatch = confirmation.length > 0 && confirmation !== password;
  const canSubmit = password.length >= 12 && confirmation === password && ack && !busy;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!canSubmit) return;
    setBusy(true);
    setError(null);
    try {
      const status = await api.vaultInitialize(password, confirmation);
      // Clear the copies kept by this component before moving on.
      setPassword("");
      setConfirmation("");
      setPhase(status.state);
    } catch (err) {
      setError(err as AppError);
      setBusy(false);
    }
  };

  return (
    <form className="flex flex-col gap-5" onSubmit={submit} noValidate>
      <h1 className="text-2xl font-semibold tracking-tight">{t("create.title")}</h1>
      <PasswordField
        label={t("create.password")}
        value={password}
        onChange={(e) => setPassword(e.target.value)}
        hint={t("create.requirements")}
        autoFocus
        disabled={busy}
      />
      <StrengthMeter password={password} />
      <PasswordField
        label={t("create.confirm")}
        value={confirmation}
        onChange={(e) => setConfirmation(e.target.value)}
        error={mismatch ? t("create.mismatch") : null}
        disabled={busy}
      />
      <label className="flex items-start gap-2 text-sm">
        <input type="checkbox" className="mt-0.5 size-4 accent-primary" checked={ack} onChange={(e) => setAck(e.target.checked)} disabled={busy} />
        <span>{t("create.ack")}</span>
      </label>
      <ErrorMessage error={error} />
      {busy && <p className="text-sm text-muted" aria-live="polite">{t("create.creating")}</p>}
      <div className="flex justify-between">
        <Button variant="ghost" onClick={onBack} disabled={busy}>{t("common:actions.back")}</Button>
        <Button type="submit" variant="primary" busy={busy} disabled={!canSubmit}>{t("create.submit")}</Button>
      </div>
    </form>
  );
}
