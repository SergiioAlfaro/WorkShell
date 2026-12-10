import * as Tabs from "@radix-ui/react-tabs";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import { ArrowDown, ArrowUp, FolderOpen, TriangleAlert } from "lucide-react";
import { useEffect, useMemo, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import { useData } from "@/app/dataStore";
import type { AgentStatus } from "@/shared/ipc/bindings/AgentStatus";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { AuthMethod } from "@/shared/ipc/bindings/AuthMethod";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { ConnectionInput } from "@/shared/ipc/bindings/ConnectionInput";
import type { SecretUpdate } from "@/shared/ipc/bindings/SecretUpdate";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";
import { Field, PasswordField } from "@/shared/ui/Field";

import { KnockingTab, knockForm, knockInput } from "./KnockingTab";

const ALL_METHODS: AuthMethod[] = ["agent", "public_key", "password", "keyboard_interactive"];
const SELECT = "h-10 rounded-lg border border-control bg-surface px-3 text-sm";
/** Placeholder for a stored secret: its value is never sent to the UI. */
const MASK = "\u2022".repeat(8);

interface MethodRow {
  method: AuthMethod;
  enabled: boolean;
}

function initialMethods(c?: Connection): MethodRow[] {
  const enabled = c?.authMethods ?? ["agent", "public_key", "password"];
  const rest = ALL_METHODS.filter((m) => !enabled.includes(m));
  return [...enabled.map((m) => ({ method: m, enabled: true })), ...rest.map((m) => ({ method: m, enabled: false }))];
}

/** Editor for a stored secret: never shows the saved value. */
function SecretEditor(props: {
  label: string;
  saveLabel: string;
  saved: boolean;
  value: SecretUpdate;
  onChange: (u: SecretUpdate) => void;
  error?: string | null;
}) {
  const { t } = useTranslation("connections");
  const { label, saveLabel, saved, value, onChange, error } = props;
  const editing = value.action === "set";
  if (saved && !editing) {
    return (
      <div className="flex flex-col gap-1.5">
        <span className="text-sm font-medium">{label}</span>
        <div className="flex items-center gap-2">
          <span className={`text-sm ${value.action === "clear" ? "text-muted line-through" : "text-success"}`}>
            {MASK} {t("form.secretSaved")}
          </span>
          <Button variant="ghost" onClick={() => onChange({ action: "set", value: "" })}>
            {t("form.secretReplace")}
          </Button>
          <Button variant="ghost" onClick={() => onChange(value.action === "clear" ? { action: "keep" } : { action: "clear" })}>
            {t("form.secretRemove")}
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-2">
      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          className="size-4 accent-primary"
          checked={editing}
          onChange={(e) => onChange(e.target.checked ? { action: "set", value: "" } : { action: saved ? "keep" : "keep" })}
        />
        {saveLabel}
      </label>
      {editing && (
        <PasswordField
          label={label}
          value={value.value}
          onChange={(e) => onChange({ action: "set", value: e.target.value })}
          error={error}
        />
      )}
    </div>
  );
}

export function ConnectionForm({ connection, onClose, onSaved }: { connection?: Connection; onClose: () => void; onSaved: (c: Connection) => void }) {
  const { t } = useTranslation(["connections", "errors"]);
  const groups = useData((s) => s.groups);
  const connections = useData((s) => s.connections);
  const c = connection;
  const [form, setForm] = useState({
    name: c?.name ?? "",
    host: c?.host ?? "",
    port: String(c?.port ?? 22),
    username: c?.username ?? "",
    description: c?.description ?? "",
    groupId: c?.groupId ?? "",
    keyPath: c?.keyPath ?? "",
    jumpConnectionId: c?.jumpConnectionId ?? "",
    transferProtocol: c?.transferProtocol ?? "sftp",
    connectTimeoutSecs: String(c?.options.connectTimeoutSecs ?? 15),
    keepaliveSecs: String(c?.options.keepaliveSecs ?? 10),
    compression: c?.options.compression ?? false,
    legacyAlgorithms: c?.options.legacyAlgorithms ?? false,
    isFavorite: c?.isFavorite ?? false,
  });
  const [methods, setMethods] = useState<MethodRow[]>(() => initialMethods(c));
  const [password, setPassword] = useState<SecretUpdate>({ action: "keep" });
  const [passphrase, setPassphrase] = useState<SecretUpdate>({ action: "keep" });
  const [agent, setAgent] = useState<AgentStatus | null>(null);
  const [knock, setKnock] = useState(() => knockForm(c?.portKnocking));
  const [tab, setTab] = useState("general");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    api.sshAgentStatus().then(setAgent, () => setAgent(null));
  }, []);

  const set = <K extends keyof typeof form>(k: K, v: (typeof form)[K]) => setForm((f) => ({ ...f, [k]: v }));
  const enabled = methods.filter((m) => m.enabled).map((m) => m.method);
  const field = error?.code === "INVALID_INPUT" ? (error.details?.["field"] as string | undefined) : undefined;
  const fieldError = (name: string) => (field === name ? t(`form.errors.${name}`) : null);
  const methodsError = fieldError("authMethods");

  // A connection cannot jump through itself or through one that jumps through it.
  const jumpChoices = useMemo(() => connections.filter((x) => x.id !== c?.id), [connections, c?.id]);

  const move = (i: number, d: -1 | 1) =>
    setMethods((m) => {
      const j = i + d;
      if (j < 0 || j >= m.length) return m;
      const copy = [...m];
      [copy[i], copy[j]] = [copy[j]!, copy[i]!];
      return copy;
    });

  const browse = async () => {
    const home = form.keyPath ? undefined : "~/.ssh";
    const picked = await openFile({ title: t("form.selectKey"), multiple: false, directory: false, defaultPath: home }).catch(() => null);
    if (typeof picked === "string") set("keyPath", picked);
  };

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    const input: ConnectionInput = {
      name: form.name,
      host: form.host,
      port: Number(form.port) || 0,
      username: form.username,
      description: form.description,
      groupId: form.groupId || null,
      authMethods: enabled,
      keyPath: form.keyPath.trim() || null,
      password,
      passphrase,
      jumpConnectionId: form.jumpConnectionId || null,
      transferProtocol: form.transferProtocol,
      options: {
        connectTimeoutSecs: Number(form.connectTimeoutSecs) || 0,
        keepaliveSecs: Number(form.keepaliveSecs) || 0,
        compression: form.compression,
        legacyAlgorithms: form.legacyAlgorithms,
      },
      portKnocking: knockInput(knock),
      isFavorite: form.isFavorite,
    };
    try {
      const saved = await api.connectionSave(c?.id ?? null, input);
      setPassword({ action: "keep" });
      setPassphrase({ action: "keep" });
      onSaved(saved);
    } catch (err) {
      const appErr = err as AppError;
      setError(appErr);
      const f = appErr.details?.["field"];
      if (typeof f === "string") {
        setTab(
          ["name", "host", "port", "username", "description"].includes(f)
            ? "general"
            : ["authMethods", "keyPath", "password", "passphrase"].includes(f)
              ? "auth"
              : f.startsWith("knock")
                ? "knocking"
                : "advanced",
        );
      }
    } finally {
      setBusy(false);
    }
  };

  const tabClass = "border-b-2 border-transparent px-3 py-2 text-sm text-muted data-[state=active]:border-primary data-[state=active]:font-medium data-[state=active]:text-primary";

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      size="lg"
      title={c ? t("form.editTitle", { name: c.name }) : t("form.createTitle")}
      footer={
        <>
          <Button onClick={onClose}>{t("common:actions.cancel")}</Button>
          <Button type="submit" form="connection-form" variant="primary" busy={busy}>
            {c ? t("form.save") : t("form.create")}
          </Button>
        </>
      }
    >
      <form id="connection-form" onSubmit={submit} noValidate>
        <Tabs.Root value={tab} onValueChange={setTab}>
          <Tabs.List className="mb-5 flex gap-2 border-b border-border">
            <Tabs.Trigger value="general" className={tabClass}>{t("form.tabs.general")}</Tabs.Trigger>
            <Tabs.Trigger value="auth" className={tabClass}>{t("form.tabs.auth")}</Tabs.Trigger>
            <Tabs.Trigger value="advanced" className={tabClass}>{t("form.tabs.advanced")}</Tabs.Trigger>
            <Tabs.Trigger value="knocking" className={tabClass}>{t("form.tabs.knocking")}</Tabs.Trigger>
          </Tabs.List>

          <Tabs.Content value="general" forceMount className="data-[state=inactive]:hidden">
            <div className="grid gap-4 md:grid-cols-2">
              <Field label={t("form.name")} placeholder={t("form.namePlaceholder")} value={form.name} onChange={(e) => set("name", e.target.value)} error={fieldError("name")} autoFocus />
              <label className="flex flex-col gap-1.5 text-sm font-medium">
                {t("form.group")}
                <select className={SELECT} value={form.groupId} onChange={(e) => set("groupId", e.target.value)}>
                  <option value="">{t("form.noGroup")}</option>
                  {groups.map((g) => (
                    <option key={g.id} value={g.id}>{g.name}</option>
                  ))}
                </select>
              </label>
              <div className="grid grid-cols-[1fr_7rem] gap-3 md:col-span-2">
                <Field label={t("form.host")} placeholder={t("form.hostPlaceholder")} value={form.host} onChange={(e) => set("host", e.target.value)} error={fieldError("host")} spellCheck={false} />
                <Field label={t("form.port")} inputMode="numeric" value={form.port} onChange={(e) => set("port", e.target.value.replace(/\D/g, ""))} error={fieldError("port")} />
              </div>
              <Field label={t("form.user")} value={form.username} onChange={(e) => set("username", e.target.value)} error={fieldError("username")} spellCheck={false} />
              <label className="flex items-center gap-2 self-end pb-2 text-sm">
                <input type="checkbox" className="size-4 accent-primary" checked={form.isFavorite} onChange={(e) => set("isFavorite", e.target.checked)} />
                {t("form.favorite")}
              </label>
              <Field className="md:col-span-2" label={t("form.description")} value={form.description} onChange={(e) => set("description", e.target.value)} error={fieldError("description")} />
            </div>
          </Tabs.Content>

          <Tabs.Content value="auth" forceMount className="flex flex-col gap-5 data-[state=inactive]:hidden">
            <fieldset>
              <legend className="text-sm font-medium">{t("form.methods")}</legend>
              <p className="mb-2 text-xs text-muted">{t("form.methodsHint")}</p>
              <ol className="flex flex-col gap-1.5">
                {methods.map((m, i) => (
                  <li key={m.method} className="flex items-center gap-3 rounded-lg border border-border px-3 py-2">
                    <input
                      type="checkbox"
                      className="size-4 accent-primary"
                      checked={m.enabled}
                      aria-label={t(`auth.${m.method}`)}
                      onChange={(e) => setMethods((ms) => ms.map((x) => (x.method === m.method ? { ...x, enabled: e.target.checked } : x)))}
                    />
                    <span className={`flex-1 text-sm ${m.enabled ? "" : "text-muted"}`}>{t(`auth.${m.method}`)}</span>
                    <button type="button" className="rounded p-1 text-muted hover:text-text disabled:opacity-30" disabled={i === 0} onClick={() => move(i, -1)} aria-label={t("form.moveUp")}>
                      <ArrowUp className="size-4" aria-hidden />
                    </button>
                    <button type="button" className="rounded p-1 text-muted hover:text-text disabled:opacity-30" disabled={i === methods.length - 1} onClick={() => move(i, 1)} aria-label={t("form.moveDown")}>
                      <ArrowDown className="size-4" aria-hidden />
                    </button>
                  </li>
                ))}
              </ol>
              {methodsError && (
                <p role="alert" className="mt-1 text-xs font-medium text-danger">
                  {methodsError}
                </p>
              )}
              <p className="mt-2 text-xs text-muted">
                {agent?.available ? `${t("form.agentAvailable", { count: agent.identities })} ${t("form.agentRecommended")}` : t("form.agentUnavailable")}
              </p>
            </fieldset>

            {enabled.includes("public_key") && (
              <div className="flex flex-col gap-3">
                <div className="flex items-end gap-2">
                  <Field className="flex-1" label={t("form.keyPath")} value={form.keyPath} onChange={(e) => set("keyPath", e.target.value)} hint={t("form.keyPathHint")} error={fieldError("keyPath")} spellCheck={false} />
                  <Button icon={<FolderOpen className="size-4" aria-hidden />} onClick={() => void browse()} className="mb-6">
                    {t("form.browse")}
                  </Button>
                </div>
                <SecretEditor label={t("form.passphrase")} saveLabel={t("form.savePassphrase")} saved={!!c?.hasPassphrase} value={passphrase} onChange={setPassphrase} error={fieldError("passphrase")} />
              </div>
            )}
            {(enabled.includes("password") || enabled.includes("keyboard_interactive")) && (
              <div className="flex flex-col gap-1">
                <SecretEditor label={t("form.password")} saveLabel={t("form.savePassword")} saved={!!c?.hasPassword} value={password} onChange={setPassword} error={fieldError("password")} />
                <p className="text-xs text-muted">{t("form.passwordAsk")}</p>
              </div>
            )}
          </Tabs.Content>

          <Tabs.Content value="advanced" forceMount className="grid gap-4 data-[state=inactive]:hidden md:grid-cols-2">
            <label className="flex flex-col gap-1.5 text-sm font-medium md:col-span-2">
              {t("form.jump")}
              <select className={SELECT} value={form.jumpConnectionId} onChange={(e) => set("jumpConnectionId", e.target.value)}>
                <option value="">{t("form.noJump")}</option>
                {jumpChoices.map((x) => (
                  <option key={x.id} value={x.id}>{`${x.name} (${x.username}@${x.host}:${x.port})`}</option>
                ))}
              </select>
              <span className="text-xs font-normal text-muted">{t("form.jumpHint")}</span>
            </label>
            <label className="flex flex-col gap-1.5 text-sm font-medium">
              {t("form.protocol")}
              <select className={SELECT} value={form.transferProtocol} onChange={(e) => set("transferProtocol", e.target.value as "sftp" | "scp")}>
                <option value="sftp">{t("form.sftp")}</option>
                <option value="scp">{t("form.scp")}</option>
              </select>
            </label>
            <div />
            <Field label={t("form.timeout")} inputMode="numeric" value={form.connectTimeoutSecs} onChange={(e) => set("connectTimeoutSecs", e.target.value.replace(/\D/g, ""))} error={fieldError("connectTimeoutSecs")} />
            <Field label={t("form.keepalive")} inputMode="numeric" value={form.keepaliveSecs} onChange={(e) => set("keepaliveSecs", e.target.value.replace(/\D/g, ""))} error={fieldError("keepaliveSecs")} />
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" className="size-4 accent-primary" checked={form.compression} onChange={(e) => set("compression", e.target.checked)} />
              {t("form.compression")}
            </label>
            <div className="md:col-span-2">
              <label className="flex items-center gap-2 text-sm">
                <input type="checkbox" className="size-4 accent-primary" checked={form.legacyAlgorithms} onChange={(e) => set("legacyAlgorithms", e.target.checked)} />
                {t("form.legacy")}
              </label>
              {form.legacyAlgorithms && (
                <p className="mt-1 flex items-center gap-2 text-xs text-warning">
                  <TriangleAlert className="size-3.5" aria-hidden />
                  {t("form.legacyWarning")}
                </p>
              )}
            </div>
          </Tabs.Content>

          <Tabs.Content value="knocking" forceMount className="data-[state=inactive]:hidden">
            <KnockingTab
              value={knock}
              onChange={setKnock}
              host={form.host}
              port={form.port}
              name={form.name}
              hasJump={!!form.jumpConnectionId}
              fieldError={(name) => {
                if (field !== name) return null;
                const reason = error?.details?.["reason"];
                return t([`form.errors.${name}_${String(reason)}`, `form.errors.${name}`]);
              }}
            />
          </Tabs.Content>
        </Tabs.Root>
        {error && !field && (
          <div className="mt-4">
            <ErrorMessage error={error} />
          </div>
        )}
      </form>
    </Dialog>
  );
}
