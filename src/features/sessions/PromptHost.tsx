import { Copy, KeyRound, ShieldAlert, ShieldQuestion } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import type { PromptEvent } from "@/shared/ipc/bindings/PromptEvent";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { Field, PasswordField } from "@/shared/ui/Field";
import { toast } from "@/shared/ui/toast";

type HostKeyPrompt = Extract<PromptEvent["prompt"], { kind: "hostKey" }>;
type CredPrompt = Exclude<PromptEvent["prompt"], { kind: "hostKey" }>;

/**
 * Shows the questions raised by connections (SECURITY §6–7), one at a time.
 * Prompts cannot be dismissed by clicking outside: the user must decide.
 */
export function PromptHost() {
  const [queue, setQueue] = useState<PromptEvent[]>([]);

  useEffect(() => {
    const subs = [
      api.onPrompt((p) => setQueue((q) => [...q, p])),
      api.onPromptClosed((c) => setQueue((q) => q.filter((p) => p.id !== c.id))),
    ];
    return () => subs.forEach((s) => void s.then((u) => u()));
  }, []);

  const current = queue[0];
  if (!current) return null;
  const done = () => setQueue((q) => q.slice(1));
  return current.prompt.kind === "hostKey" ? (
    <HostKeyDialog key={current.id} event={current} prompt={current.prompt} onDone={done} />
  ) : (
    <CredentialDialog key={current.id} event={current} prompt={current.prompt} onDone={done} />
  );
}

/** An answer that does not reach the backend must never fail silently. */
function reportFailure(e: unknown) {
  toast({ tone: "error", title: (e as { code?: string })?.code ?? "PROMPT_NOT_FOUND" });
}

function hostLabel(host: string, port: number) {
  return port === 22 ? host : `${host}:${port}`;
}

function HostKeyDialog({ event, prompt, onDone }: { event: PromptEvent; prompt: HostKeyPrompt; onDone: () => void }) {
  const { t } = useTranslation(["sessions"]);
  const [alsoUser, setAlsoUser] = useState(false);
  const [copied, setCopied] = useState(false);
  const host = hostLabel(prompt.host, prompt.port);
  const answer = (decision: Parameters<typeof api.promptAnswerHostKey>[1]) => {
    void api.promptAnswerHostKey(event.id, decision).catch(reportFailure);
    onDone();
  };
  const keyFile = prompt.keyType.replace(/^ssh-/, "").replace(/-.*$/, "").replace("ecdsa", "ecdsa");
  return (
    <Dialog
      open
      onOpenChange={() => undefined}
      modal
      tone="warning"
      title={
        <span className="flex items-center gap-2">
          <ShieldQuestion className="size-5 text-warning" aria-hidden />
          {t("hostKey.title")}
        </span>
      }
      description={t("hostKey.body", { host })}
      footer={
        <>
          <Button variant="primary" autoFocus onClick={() => answer({ decision: "reject" })}>
            {t("hostKey.reject")}
          </Button>
          <Button onClick={() => answer({ decision: "acceptOnce" })}>{t("hostKey.acceptOnce")}</Button>
          <Button onClick={() => answer({ decision: "acceptAndSave", alsoUserFile: alsoUser })}>{t("hostKey.acceptSave")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-4 text-sm">
        <p className="text-muted">
          {t("credential.via", { name: event.connectionName })}
          {prompt.hopLabel !== event.connectionName && <> · {t("hostKey.hop", { hop: prompt.hopLabel })}</>}
        </p>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 rounded-lg bg-bg p-4">
          <dt className="text-muted">{t("hostKey.keyType")}</dt>
          <dd className="font-mono">{prompt.keyType}</dd>
          <dt className="text-muted">{t("hostKey.fingerprint")}</dt>
          <dd className="flex items-center gap-2">
            <code data-selectable className="font-mono text-[13px] break-all">{prompt.fingerprint}</code>
            <button
              type="button"
              className="shrink-0 rounded p-1 text-muted hover:text-text"
              aria-label={t("hostKey.copy")}
              title={copied ? t("hostKey.copied") : t("hostKey.copy")}
              onClick={() => void navigator.clipboard?.writeText(prompt.fingerprint).then(() => setCopied(true))}
            >
              <Copy className="size-4" aria-hidden />
            </button>
          </dd>
        </dl>
        {prompt.otherTypesKnown && <p className="text-warning">{t("hostKey.otherTypes")}</p>}
        <p>{t("hostKey.verify", { type: keyFile })}</p>
        <label className="flex items-start gap-2">
          <input type="checkbox" className="mt-0.5 size-4 accent-primary" checked={alsoUser} onChange={(e) => setAlsoUser(e.target.checked)} />
          <span>{t("hostKey.alsoUser")}</span>
        </label>
      </div>
    </Dialog>
  );
}

function CredentialDialog({ event, prompt, onDone }: { event: PromptEvent; prompt: CredPrompt; onDone: () => void }) {
  const { t } = useTranslation(["sessions"]);
  const fields =
    prompt.kind === "keyboardInteractive" ? prompt.prompts : [{ text: prompt.kind === "password" ? t("credential.passwordField") : t("credential.passphraseField"), echo: false }];
  const [values, setValues] = useState<string[]>(() => fields.map(() => ""));

  const finish = (v: string[] | null) => {
    void api.promptAnswerCredential(event.id, v).catch(reportFailure);
    setValues(fields.map(() => ""));
    onDone();
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    finish(values);
  };

  const title =
    prompt.kind === "password"
      ? t("credential.passwordTitle", { user: prompt.user, host: prompt.host })
      : prompt.kind === "passphrase"
        ? t("credential.passphraseTitle")
        : t("credential.kbdTitle", { user: prompt.user, host: prompt.host });

  return (
    <Dialog
      open
      onOpenChange={() => undefined}
      modal
      size="sm"
      title={
        <span className="flex items-center gap-2">
          <KeyRound className="size-5 text-primary" aria-hidden />
          {title}
        </span>
      }
      description={
        <>
          {t("credential.via", { name: event.connectionName })}
          {prompt.hopLabel !== event.connectionName && <> · {t("credential.hop", { hop: prompt.hopLabel })}</>}
        </>
      }
    >
      <form onSubmit={submit} className="flex flex-col gap-4" noValidate>
        {event.groupSensitive && (
          <p className="flex items-center gap-2 text-sm font-medium text-danger">
            <ShieldAlert className="size-4" aria-hidden />
            {t("credential.sensitive")}
          </p>
        )}
        {"retry" in prompt && prompt.retry && <p className="text-sm text-warning">{t("credential.retry")}</p>}
        {prompt.kind === "passphrase" && <p className="text-sm break-all text-muted">{t("credential.passphraseBody", { path: prompt.keyPath })}</p>}
        {prompt.kind === "keyboardInteractive" && prompt.instructions && <p className="text-sm text-muted">{prompt.instructions}</p>}
        {fields.map((f, i) =>
          f.echo ? (
            <Field key={i} label={f.text} value={values[i] ?? ""} autoFocus={i === 0} onChange={(e) => setValues((v) => v.map((x, j) => (j === i ? e.target.value : x)))} />
          ) : (
            <PasswordField key={i} label={f.text} value={values[i] ?? ""} autoFocus={i === 0} onChange={(e) => setValues((v) => v.map((x, j) => (j === i ? e.target.value : x)))} />
          ),
        )}
        <p className="text-xs text-muted">{t("credential.notSaved")}</p>
        <div className="flex justify-end gap-2">
          <Button onClick={() => finish(null)}>{t("credential.cancel")}</Button>
          <Button type="submit" variant="primary">
            {t("credential.submit")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
