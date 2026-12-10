import {
  Archive,
  Bell,
  CheckCircle2,
  Database,
  FileDown,
  Info,
  Monitor,
  Moon,
  Network,
  Settings2,
  ShieldAlert,
  ShieldCheck,
  SquareTerminal,
  Sun,
  Activity,
} from "lucide-react";
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import { useSettings } from "@/app/settingsStore";
import { useAppStore } from "@/app/store";
import { LANGUAGES, isAvailable, resolveLanguage } from "@/i18n";
import { useUpdatePrefs } from "@/shared/hooks/usePrefs";
import { formatBytes } from "@/shared/format";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { AppInfo } from "@/shared/ipc/bindings/AppInfo";
import type { AppSettings } from "@/shared/ipc/bindings/AppSettings";
import type { CursorStyle } from "@/shared/ipc/bindings/CursorStyle";
import type { DataInfo } from "@/shared/ipc/bindings/DataInfo";
import type { TerminalFont } from "@/shared/ipc/bindings/TerminalFont";
import type { TerminalTheme } from "@/shared/ipc/bindings/TerminalTheme";
import type { Theme } from "@/shared/ipc/bindings/Theme";
import { api, toAppError } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Card } from "@/shared/ui/Card";
import { ConfirmResetDialog } from "@/shared/ui/ConfirmResetDialog";
import { ErrorMessage, useErrorText } from "@/shared/ui/ErrorMessage";
import { PasswordField } from "@/shared/ui/Field";
import { StrengthMeter } from "@/shared/ui/StrengthMeter";
import { toast } from "@/shared/ui/toast";

import { FONT_FAMILIES, terminalTheme } from "@/features/terminal/xtermTheme";

import { KnownHostsSection } from "./KnownHostsSection";
import { notificationPermission } from "./notifications";

const MONITOR_CHOICES = [2, 5, 10, 15, 30, 60];
const COMMAND_RETENTION_CHOICES = [7, 30, 90, 180, 365];
const PARALLEL_CHOICES = [1, 2, 3, 4, 5, 6, 7, 8];
const RETENTION_CHOICES = [30, 90, 180, 365, 0];
const FONT_SIZES = [10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28];
const SCROLLBACK_CHOICES = [1000, 5000, 10000, 50000];
const FONTS: TerminalFont[] = ["jetbrains_mono", "system_monospace"];
const CURSORS: CursorStyle[] = ["block", "bar", "underline"];
const TERM_THEMES: TerminalTheme[] = ["auto", "dark", "light"];

const SECTIONS = ["general", "security", "terminal", "transfers", "monitorHistory", "notifications", "data", "knownHosts", "about"] as const;
type SectionId = (typeof SECTIONS)[number];

const selectClass = "h-10 rounded-lg border border-control bg-surface px-3 text-sm font-normal text-text";

/** Settings (UI_UX §3.10), grouped in sections with an index (RF-CFG). */
export function SettingsPage() {
  const { t } = useTranslation("settings");
  const settings = useSettings((s) => s.settings);
  const load = useSettings((s) => s.load);
  const [info, setInfo] = useState<AppInfo | null>(null);
  useEffect(() => {
    void api.appInfo().then(setInfo);
    if (!useSettings.getState().settings) void load().catch(() => undefined);
  }, [load]);
  const jump = (id: SectionId) => document.getElementById(`settings-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" });

  return (
    <div className="mx-auto flex max-w-5xl gap-8">
      <nav aria-label={t("index")} className="sticky top-0 hidden w-48 shrink-0 self-start xl:block">
        <ul className="flex flex-col gap-1 text-sm">
          {SECTIONS.map((id) => (
            <li key={id}>
              <button type="button" onClick={() => jump(id)} className="w-full rounded-md px-3 py-1.5 text-left text-muted hover:bg-primary-subtle hover:text-text">
                {t(`sections.${id}`)}
              </button>
            </li>
          ))}
        </ul>
      </nav>
      <div className="flex min-w-0 flex-1 flex-col gap-6">
        <Anchor id="general">
          <GeneralSection />
        </Anchor>
        {settings ? (
          <>
            <Anchor id="security">
              <SecuritySection settings={settings} autoLockChoices={info?.autoLockChoices ?? [0, 5, 10, 15, 30, 60]} />
            </Anchor>
            <Anchor id="terminal">
              <TerminalSection settings={settings} />
            </Anchor>
            <Anchor id="transfers">
              <TransfersSection settings={settings} />
            </Anchor>
            <Anchor id="monitorHistory">
              <MonitorHistorySection settings={settings} />
            </Anchor>
            <Anchor id="notifications">
              <NotificationsSection settings={settings} />
            </Anchor>
          </>
        ) : null}
        <Anchor id="data">
          <DataSection />
        </Anchor>
        <Anchor id="knownHosts">
          <KnownHostsSection />
        </Anchor>
        <Anchor id="about">
          <Card title={t("sections.about")} icon={<Info className="size-4" aria-hidden />}>
            <p className="font-medium">{info ? t("about.version", { version: info.version }) : ""}</p>
            <p className="mt-1 text-sm text-muted">{t("about.description")}</p>
            <p className="mt-3 text-sm text-muted">{t("about.data")}</p>
            <Link to="/help" className="mt-3 inline-block text-sm text-primary hover:underline">
              {t("about.more")}
            </Link>
          </Card>
        </Anchor>
      </div>
    </div>
  );
}

function Anchor({ id, children }: { id: SectionId; children: ReactNode }) {
  return (
    <div id={`settings-${id}`} className="scroll-mt-4" data-settings-section={id}>
      {children}
    </div>
  );
}

/** Saves one change and shows any error next to the section. */
function useSave() {
  const save = useSettings((s) => s.save);
  const [error, setError] = useState<AppError | null>(null);
  const run = async (patch: Partial<AppSettings>) => {
    setError(null);
    try {
      await save(patch);
    } catch (e) {
      setError(toAppError(e));
    }
  };
  return { save: run, error };
}

function Select<T extends string | number>({
  label,
  value,
  choices,
  render,
  onChange,
  setting,
  disabled = false,
  wide = false,
}: {
  label: string;
  value: T;
  choices: readonly T[];
  render: (v: T) => string;
  onChange: (v: T) => void;
  setting: string;
  disabled?: boolean;
  /** Both columns: for choices with long names. */
  wide?: boolean;
}) {
  return (
    <label className={`flex flex-col gap-1.5 text-sm font-medium ${wide ? "md:col-span-2" : ""}`}>
      {label}
      <select
        className={selectClass}
        value={String(value)}
        disabled={disabled}
        onChange={(e) => {
          const v = choices.find((c) => String(c) === e.target.value);
          if (v !== undefined) onChange(v);
        }}
        data-setting={setting}
      >
        {choices.map((c) => (
          <option key={String(c)} value={String(c)}>
            {render(c)}
          </option>
        ))}
      </select>
    </label>
  );
}

function Check({ label, hint, checked, onChange, setting, wide = true }: { label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void; setting: string; wide?: boolean }) {
  return (
    <label className={`flex items-start gap-3 text-sm ${wide ? "md:col-span-2" : ""}`}>
      <input type="checkbox" className="mt-0.5 size-4 accent-primary" checked={checked} onChange={(e) => onChange(e.target.checked)} data-setting={setting} />
      <span>
        <span className="font-medium">{label}</span>
        {hint && <span className="mt-0.5 block text-xs text-muted">{hint}</span>}
      </span>
    </label>
  );
}

function GeneralSection() {
  const { t } = useTranslation(["settings", "common"]);
  const prefs = useAppStore((s) => s.prefs);
  const update = useUpdatePrefs();
  const themes: { value: Theme; icon: React.ReactNode }[] = [
    { value: "light", icon: <Sun className="size-4" aria-hidden /> },
    { value: "dark", icon: <Moon className="size-4" aria-hidden /> },
    { value: "system", icon: <Monitor className="size-4" aria-hidden /> },
  ];
  return (
    <Card title={t("sections.general")} icon={<Settings2 className="size-4" aria-hidden />}>
      <div className="grid gap-6 md:grid-cols-2">
        <label className="flex flex-col gap-1.5 text-sm font-medium">
          {t("general.language")}
          <select
            className={selectClass}
            value={resolveLanguage(prefs.language)}
            onChange={(e) => update({ language: e.target.value })}
          >
            {LANGUAGES.map((l) => (
              <option key={l.code} value={l.code} disabled={!isAvailable(l.code)}>
                {isAvailable(l.code) ? l.name : t("general.languageSoon", { name: l.name })}
              </option>
            ))}
          </select>
          <span className="text-xs font-normal text-muted">{t("general.languageHint")}</span>
        </label>
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1.5 text-sm font-medium">{t("general.theme")}</legend>
          <div className="flex gap-2" role="radiogroup">
            {themes.map((th) => (
              <button
                key={th.value}
                type="button"
                role="radio"
                aria-checked={prefs.theme === th.value}
                onClick={() => update({ theme: th.value })}
                className={`flex h-10 flex-1 items-center justify-center gap-2 rounded-lg border text-sm ${
                  prefs.theme === th.value ? "border-primary bg-primary-subtle font-medium text-primary" : "border-border text-muted hover:text-text"
                }`}
              >
                {th.icon}
                {t(`common:theme.${th.value}`)}
              </button>
            ))}
          </div>
        </fieldset>
      </div>
    </Card>
  );
}

function SecuritySection({ settings, autoLockChoices }: { settings: AppSettings; autoLockChoices: number[] }) {
  const { t } = useTranslation(["settings", "common"]);
  const { save, error } = useSave();
  return (
    <Card title={t("sections.security")} icon={<ShieldCheck className="size-4" aria-hidden />}>
      <div className="flex flex-col gap-6">
        <ErrorMessage error={error} />
        <div className="grid gap-6 md:grid-cols-2">
          <Select
            label={t("security.autoLock")}
            value={settings.autoLockMinutes}
            choices={autoLockChoices}
            render={(m) => (m === 0 ? t("security.autoLockNever") : t("security.autoLockMinutes", { count: m }))}
            onChange={(v) => void save({ autoLockMinutes: v })}
            setting="autoLockMinutes"
          />
          <Check
            label={t("security.keepSessions")}
            hint={t("security.keepSessionsHint")}
            checked={settings.keepSessionsOnLock}
            onChange={(v) => void save({ keepSessionsOnLock: v })}
            setting="keepSessionsOnLock"
            wide={false}
          />
        </div>
        <ChangePasswordForm />
      </div>
    </Card>
  );
}

function TerminalSection({ settings }: { settings: AppSettings }) {
  const { t } = useTranslation("settings");
  const { save, error } = useSave();
  useAppStore((s) => s.prefs.theme); // re-render on theme changes
  const palette = terminalTheme(settings.terminalTheme);
  return (
    <Card title={t("sections.terminal")} icon={<SquareTerminal className="size-4" aria-hidden />}>
      <ErrorMessage error={error} />
      <div className="grid gap-6 md:grid-cols-3">
        <Select label={t("terminal.font")} value={settings.terminalFont} choices={FONTS} render={(f) => t(`terminal.fonts.${f}`)} onChange={(v) => void save({ terminalFont: v })} setting="terminalFont" wide />
        <Select label={t("terminal.size")} value={settings.terminalFontSize} choices={FONT_SIZES} render={(n) => t("terminal.points", { count: n })} onChange={(v) => void save({ terminalFontSize: v })} setting="terminalFontSize" />
        <Select
          label={t("terminal.scrollback")}
          value={settings.terminalScrollback}
          choices={SCROLLBACK_CHOICES}
          render={(n) => t("terminal.lines", { count: n, formatted: n.toLocaleString() })}
          onChange={(v) => void save({ terminalScrollback: v })}
          setting="terminalScrollback"
        />
        <Select label={t("terminal.cursor")} value={settings.terminalCursor} choices={CURSORS} render={(c) => t(`terminal.cursors.${c}`)} onChange={(v) => void save({ terminalCursor: v })} setting="terminalCursor" />
        <Select label={t("terminal.theme")} value={settings.terminalTheme} choices={TERM_THEMES} render={(c) => t(`terminal.themes.${c}`)} onChange={(v) => void save({ terminalTheme: v })} setting="terminalTheme" />
        <div className="flex items-end pb-2.5">
          <Check label={t("terminal.blink")} checked={settings.terminalCursorBlink} onChange={(v) => void save({ terminalCursorBlink: v })} setting="terminalCursorBlink" wide={false} />
        </div>
      </div>
      <p
        className="mt-5 rounded-lg border border-border px-4 py-3"
        style={{ fontFamily: FONT_FAMILIES[settings.terminalFont], fontSize: `${settings.terminalFontSize}px`, lineHeight: 1.2, background: palette.background, color: palette.foreground }}
        aria-label={t("terminal.preview")}
      >
        {t("terminal.sample")}
      </p>
      <p className="mt-2 text-xs text-muted">{t("terminal.applies")}</p>
    </Card>
  );
}

function TransfersSection({ settings }: { settings: AppSettings }) {
  const { t } = useTranslation("settings");
  const { save, error } = useSave();
  return (
    <Card title={t("sections.transfers")} icon={<Network className="size-4" aria-hidden />}>
      <ErrorMessage error={error} />
      <div className="grid gap-6 md:grid-cols-2">
        <Select label={t("transfers.parallel")} value={settings.transfersMaxParallel} choices={PARALLEL_CHOICES} render={(n) => String(n)} onChange={(v) => void save({ transfersMaxParallel: v })} setting="transfersMaxParallel" />
        <Check label={t("transfers.autoRetry")} hint={t("transfers.autoRetryHint")} checked={settings.transfersAutoRetry} onChange={(v) => void save({ transfersAutoRetry: v })} setting="transfersAutoRetry" wide={false} />
      </div>
    </Card>
  );
}

function MonitorHistorySection({ settings }: { settings: AppSettings }) {
  const { t } = useTranslation("settings");
  const { save, error } = useSave();
  return (
    <Card title={t("sections.monitorHistory")} icon={<Activity className="size-4" aria-hidden />}>
      <ErrorMessage error={error} />
      <div className="grid gap-6 md:grid-cols-2">
        <Select label={t("monitor.interval")} value={settings.monitorIntervalSeconds} choices={MONITOR_CHOICES} render={(n) => t("monitor.seconds", { count: n })} onChange={(v) => void save({ monitorIntervalSeconds: v })} setting="monitorIntervalSeconds" />
        <Select
          label={t("security.retention")}
          value={settings.historyRetentionDays}
          choices={RETENTION_CHOICES}
          render={(d) => (d === 0 ? t("security.retentionForever") : t("security.retentionDays", { count: d }))}
          onChange={(v) => void save({ historyRetentionDays: v })}
          setting="historyRetentionDays"
        />
        <Check label={t("commands.enabled")} hint={t("commands.hint")} checked={settings.commandHistoryEnabled} onChange={(v) => void save({ commandHistoryEnabled: v })} setting="commandHistoryEnabled" />
        <Select
          label={t("commands.retention")}
          value={settings.commandHistoryRetentionDays}
          choices={COMMAND_RETENTION_CHOICES}
          render={(d) => t("security.retentionDays", { count: d })}
          onChange={(v) => void save({ commandHistoryRetentionDays: v })}
          setting="commandHistoryRetentionDays"
          disabled={!settings.commandHistoryEnabled}
        />
      </div>
    </Card>
  );
}

function NotificationsSection({ settings }: { settings: AppSettings }) {
  const { t } = useTranslation("settings");
  const { save, error } = useSave();
  const [permission, setPermission] = useState<string | null>(null);
  useEffect(() => {
    void notificationPermission(false).then(setPermission);
  }, []);
  const enable = async (patch: Partial<AppSettings>) => {
    if (Object.values(patch).some(Boolean)) setPermission(await notificationPermission(true));
    await save(patch);
  };
  return (
    <Card title={t("sections.notifications")} icon={<Bell className="size-4" aria-hidden />}>
      <ErrorMessage error={error} />
      <p className="mb-4 text-sm text-muted">{t("notifications.hint")}</p>
      <div className="grid gap-4">
        <Check label={t("notifications.transfers")} checked={settings.notifyTransfers} onChange={(v) => void enable({ notifyTransfers: v })} setting="notifyTransfers" />
        <Check label={t("notifications.disconnects")} checked={settings.notifyDisconnects} onChange={(v) => void enable({ notifyDisconnects: v })} setting="notifyDisconnects" />
      </div>
      {permission === "denied" && <p className="mt-3 text-sm text-warning">{t("notifications.denied")}</p>}
    </Card>
  );
}

function DataSection() {
  const { t, i18n } = useTranslation(["settings", "common"]);
  const errorText = useErrorText();
  const setPhase = useAppStore((s) => s.setPhase);
  const [info, setInfo] = useState<DataInfo | null>(null);
  const [busy, setBusy] = useState<"backup" | "export" | null>(null);
  const refresh = () => api.dataInfo().then(setInfo, () => undefined);
  useEffect(() => {
    void refresh();
  }, []);
  const lang = i18n.language;
  const run = async (kind: "backup" | "export") => {
    setBusy(kind);
    try {
      if (kind === "backup") {
        const r = await api.dataBackup();
        if (r) toast({ tone: "success", title: t("data.backupDone"), body: r.path });
      } else {
        const r = await api.connectionsExport();
        if (r) toast({ tone: "success", title: t("data.exportDone", { count: r.connections }), body: r.path });
      }
      void refresh();
    } catch (e) {
      toast({ tone: "error", title: kind === "backup" ? t("data.backup") : t("data.export"), body: errorText(toAppError(e)) ?? undefined });
    } finally {
      setBusy(null);
    }
  };
  const rows: [string, string, number | undefined][] = info
    ? [
        [t("data.database"), info.dataDir, info.databaseBytes],
        [t("data.logs"), info.stateDir, info.logsBytes],
        [t("data.cache"), info.cacheDir, info.cacheBytes],
      ]
    : [];
  return (
    <Card title={t("sections.data")} icon={<Database className="size-4" aria-hidden />}>
      <dl className="grid grid-cols-[max-content_1fr_max-content] items-baseline gap-x-4 gap-y-2 text-sm" data-data-info>
        {rows.map(([label, path, bytes]) => (
          <div key={label} className="contents">
            <dt className="font-medium">{label}</dt>
            <dd className="min-w-0 truncate font-mono text-xs text-muted" title={path}>
              {path}
            </dd>
            <dd className="text-right text-xs tabular-nums text-muted">{bytes !== undefined ? formatBytes(bytes, lang) : ""}</dd>
          </div>
        ))}
      </dl>
      {info && info.migratedPaths.length > 0 && (
        <p className="mt-3 text-xs text-muted" data-migrated>{t("data.migrated")}</p>
      )}
      {info && info.legacyPaths.length > 0 && (
        <div className="mt-3 rounded-lg border border-warning/50 p-3 text-xs" data-legacy>
          <p className="font-medium text-warning">{t("data.legacy")}</p>
          <ul className="mt-1 font-mono text-muted">
            {info.legacyPaths.map((p) => (
              <li key={p} className="break-all">{p}</li>
            ))}
          </ul>
          <p className="mt-1 text-muted">{t("data.legacyHint")}</p>
        </div>
      )}
      <div className="mt-5 grid gap-4 md:grid-cols-2">
        <div className="flex flex-col gap-2 rounded-lg border border-border p-4">
          <h3 className="flex items-center gap-2 text-sm font-semibold">
            <Archive className="size-4 text-primary" aria-hidden />
            {t("data.backup")}
          </h3>
          <p className="flex-1 text-xs text-muted">{t("data.backupHint")}</p>
          <Button busy={busy === "backup"} onClick={() => void run("backup")} data-data-backup>
            {t("data.backupRun")}
          </Button>
        </div>
        <div className="flex flex-col gap-2 rounded-lg border border-border p-4">
          <h3 className="flex items-center gap-2 text-sm font-semibold">
            <FileDown className="size-4 text-primary" aria-hidden />
            {t("data.export")}
          </h3>
          <p className="flex-1 text-xs text-muted">{t("data.exportHint")}</p>
          <Button busy={busy === "export"} onClick={() => void run("export")} data-data-export>
            {t("data.exportRun")}
          </Button>
        </div>
      </div>
      <div className="mt-5 rounded-lg border border-danger/40 p-4">
        <h3 className="flex items-center gap-2 text-sm font-semibold text-danger">
          <ShieldAlert className="size-4" aria-hidden />
          {t("security.danger")}
        </h3>
        <div className="mt-2 flex flex-wrap items-center justify-between gap-4">
          <p className="text-sm text-muted">{t("security.resetBody")}</p>
          <ConfirmResetDialog trigger={<Button variant="danger">{t("security.resetButton")}</Button>} onDone={() => setPhase("uninitialized")} />
        </div>
      </div>
    </Card>
  );
}

function ChangePasswordForm() {
  const { t } = useTranslation(["settings", "lock"]);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [done, setDone] = useState(false);

  const mismatch = confirmation.length > 0 && confirmation !== next;
  const canSubmit = current.length > 0 && next.length >= 12 && next === confirmation && !busy;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!canSubmit) return;
    setBusy(true);
    setError(null);
    setDone(false);
    try {
      await api.vaultChangePassword(current, next, confirmation);
      setDone(true);
    } catch (err) {
      setError(err as AppError);
    } finally {
      setCurrent("");
      setNext("");
      setConfirmation("");
      setBusy(false);
    }
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-4 border-t border-border pt-6" noValidate>
      <h3 className="text-sm font-semibold">{t("security.changePassword")}</h3>
      <PasswordField label={t("security.current")} value={current} onChange={(e) => setCurrent(e.target.value)} disabled={busy} />
      <div className="grid gap-4 md:grid-cols-2">
        <div className="flex flex-col gap-2">
          <PasswordField label={t("security.new")} value={next} onChange={(e) => setNext(e.target.value)} hint={t("lock:create.requirements")} disabled={busy} />
          <StrengthMeter password={next} />
        </div>
        <PasswordField
          label={t("security.confirmNew")}
          value={confirmation}
          onChange={(e) => setConfirmation(e.target.value)}
          error={mismatch ? t("lock:create.mismatch") : null}
          disabled={busy}
        />
      </div>
      <ErrorMessage error={error} />
      {done && (
        <p role="status" className="flex items-center gap-2 text-sm text-success">
          <CheckCircle2 className="size-4" aria-hidden />
          {t("security.changed")}
        </p>
      )}
      <div>
        <Button type="submit" variant="primary" busy={busy} disabled={!canSubmit}>
          {t("security.changeSubmit")}
        </Button>
      </div>
    </form>
  );
}
