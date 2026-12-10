import {
  Activity,
  AlertTriangle,
  ArrowDown,
  ArrowLeftRight,
  ArrowUp,
  Clock,
  Eye,
  EyeOff,
  FileInput,
  FolderSync,
  Gauge,
  History,
  LayoutDashboard,
  Plus,
  RotateCcw,
  Server,
  ShieldCheck,
  SquareTerminal,
  Star,
  Zap,
} from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import { sessionsFor, useData } from "@/app/dataStore";
import { useSettings } from "@/app/settingsStore";
import { StateBadge, connectionState, useOpenTerminal } from "@/features/connections/ConnectionsPage";
import { useMonitor } from "@/features/monitor/monitorStore";
import { isFinished, useTransfers } from "@/features/transfer/transferStore";
import type { ActivityEvent } from "@/shared/ipc/bindings/ActivityEvent";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { DashboardCard } from "@/shared/ipc/bindings/DashboardCard";
import type { DashboardCardPref } from "@/shared/ipc/bindings/DashboardCardPref";
import type { DashboardSummary } from "@/shared/ipc/bindings/DashboardSummary";
import { api } from "@/shared/ipc/client";
import { formatBytes } from "@/shared/format";
import { Button } from "@/shared/ui/Button";
import { Card, EmptyState } from "@/shared/ui/Card";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";

/** Default order (the backend fills in any card missing from a layout). */
export const DEFAULT_LAYOUT: DashboardCardPref[] = (
  ["status", "quick_actions", "stats", "active_sessions", "favorites", "recent_connections", "transfers", "recent_errors", "recent_activity"] as DashboardCard[]
).map((card) => ({ card, visible: true }));

const WIDE = new Set<DashboardCard>(["status", "quick_actions", "stats"]);

const ICONS: Record<DashboardCard, ReactNode> = {
  status: <ShieldCheck className="size-4" aria-hidden />,
  quick_actions: <Zap className="size-4" aria-hidden />,
  stats: <Gauge className="size-4" aria-hidden />,
  active_sessions: <SquareTerminal className="size-4" aria-hidden />,
  favorites: <Star className="size-4" aria-hidden />,
  recent_connections: <Clock className="size-4" aria-hidden />,
  transfers: <FolderSync className="size-4" aria-hidden />,
  recent_errors: <AlertTriangle className="size-4" aria-hidden />,
  recent_activity: <History className="size-4" aria-hidden />,
};

/** Moves a card one place among the visible ones (hidden ones keep theirs). */
export function moveCard(layout: DashboardCardPref[], card: DashboardCard, dir: -1 | 1): DashboardCardPref[] {
  const next = [...layout];
  const i = next.findIndex((p) => p.card === card);
  let j = i + dir;
  while (j >= 0 && j < next.length && !next[j]!.visible) j += dir;
  if (i < 0 || j < 0 || j >= next.length) return layout;
  [next[i], next[j]] = [next[j]!, next[i]!];
  return next;
}

/** Dashboard (RF-DASH-01/02): cards the user can hide, show and reorder. */
export function DashboardPage() {
  const { t } = useTranslation("dashboard");
  const [data, setData] = useState<DashboardSummary | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [editing, setEditing] = useState(false);
  const navigate = useNavigate();
  const sessions = useData((s) => s.sessions);
  const settings = useSettings((s) => s.settings);
  const save = useSettings((s) => s.save);
  // Reload when sessions change (counts, latest connections).
  const sessionKey = Object.values(sessions).map((s) => s.id + s.state).join();

  useEffect(() => {
    let alive = true;
    api.dashboardSummary().then((d) => alive && setData(d), (e) => alive && setError(e as AppError));
    return () => {
      alive = false;
    };
  }, [sessionKey]);

  const layout = settings?.dashboardLayout ?? DEFAULT_LAYOUT;
  const persist = (l: DashboardCardPref[]) => void save({ dashboardLayout: l }).catch((e: AppError) => setError(e));
  const visible = layout.filter((p) => p.visible);
  const hidden = layout.filter((p) => !p.visible);

  if (error) return <ErrorMessage error={error} />;

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6" data-dashboard>
      {data && data.serversTotal === 0 && (
        <section className="flex flex-wrap items-center justify-between gap-6 rounded-xl border border-primary/30 bg-primary-subtle p-6">
          <div>
            <h2 className="text-lg font-semibold">{t("firstRun.title")}</h2>
            <p className="mt-1 text-sm text-muted">{t("firstRun.body")}</p>
          </div>
          <div className="flex shrink-0 flex-wrap gap-2">
            <Button variant="primary" icon={<Plus className="size-4" aria-hidden />} onClick={() => void navigate("/connections?action=new")}>
              {t("quick.newConnection")}
            </Button>
            <Button icon={<FileInput className="size-4" aria-hidden />} onClick={() => void navigate("/connections?action=import")}>
              {t("quick.importConfig")}
            </Button>
          </div>
        </section>
      )}

      <div className="flex items-center justify-end gap-2">
        {editing && (
          <Button variant="ghost" icon={<RotateCcw className="size-4" aria-hidden />} onClick={() => persist(DEFAULT_LAYOUT)} data-dashboard-reset>
            {t("customize.reset")}
          </Button>
        )}
        <Button
          variant={editing ? "primary" : "ghost"}
          icon={<LayoutDashboard className="size-4" aria-hidden />}
          onClick={() => setEditing((e) => !e)}
          aria-pressed={editing}
          data-dashboard-customize
        >
          {editing ? t("customize.done") : t("customize.start")}
        </Button>
      </div>

      <div className="grid gap-6 lg:grid-cols-3">
        {visible.map((p, i) => (
          <div key={p.card} className={WIDE.has(p.card) ? "lg:col-span-3" : ""} data-card={p.card}>
            <Card
              title={t(`cards.${p.card}`)}
              icon={ICONS[p.card]}
              className="h-full"
              action={
                editing ? (
                  <div className="flex gap-1" role="group" aria-label={t("customize.cardActions", { card: t(`cards.${p.card}`) })}>
                    <IconBtn label={t("customize.up")} disabled={i === 0} onClick={() => persist(moveCard(layout, p.card, -1))} data="up">
                      <ArrowUp className="size-4" aria-hidden />
                    </IconBtn>
                    <IconBtn label={t("customize.down")} disabled={i === visible.length - 1} onClick={() => persist(moveCard(layout, p.card, 1))} data="down">
                      <ArrowDown className="size-4" aria-hidden />
                    </IconBtn>
                    <IconBtn label={t("customize.hide")} onClick={() => persist(layout.map((x) => (x.card === p.card ? { ...x, visible: false } : x)))} data="hide">
                      <EyeOff className="size-4" aria-hidden />
                    </IconBtn>
                  </div>
                ) : undefined
              }
            >
              <CardBody card={p.card} data={data} />
            </Card>
          </div>
        ))}
      </div>

      {editing && hidden.length > 0 && (
        <section className="rounded-xl border border-dashed border-border p-5" data-dashboard-hidden>
          <h2 className="mb-3 text-sm font-semibold">{t("customize.hidden")}</h2>
          <ul className="flex flex-wrap gap-2">
            {hidden.map((p) => (
              <li key={p.card}>
                <Button icon={<Eye className="size-4" aria-hidden />} onClick={() => persist(layout.map((x) => (x.card === p.card ? { ...x, visible: true } : x)))} data-show-card={p.card}>
                  {t(`cards.${p.card}`)}
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {!editing && visible.length === 0 && <EmptyState>{t("customize.allHidden")}</EmptyState>}
    </div>
  );
}

function IconBtn({ label, onClick, disabled = false, children, data }: { label: string; onClick: () => void; disabled?: boolean; children: ReactNode; data: string }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={onClick}
      data-card-action={data}
      className="rounded-md p-1.5 text-muted hover:bg-primary-subtle hover:text-text disabled:opacity-40"
    >
      {children}
    </button>
  );
}

function CardBody({ card, data }: { card: DashboardCard; data: DashboardSummary | null }) {
  const { t } = useTranslation("dashboard");
  const sessions = useData((s) => s.sessions);
  switch (card) {
    case "status":
      return <ServerStatus />;
    case "quick_actions":
      return <QuickActions />;
    case "stats":
      return (
        <dl className="grid grid-cols-2 gap-4 md:grid-cols-4">
          <Stat icon={<Server className="size-4" />} label={t("summary.servers")} value={data?.serversTotal} />
          <Stat icon={<Star className="size-4" />} label={t("summary.favorites")} value={data?.favoritesTotal} />
          <Stat icon={<Zap className="size-4" />} label={t("summary.sessions")} value={data?.activeSessions} />
          <Stat icon={<ArrowLeftRight className="size-4" />} label={t("summary.transfers")} value={data?.transfersRunning} />
        </dl>
      );
    case "active_sessions":
      return Object.keys(sessions).length > 0 ? <LiveSessions /> : <EmptyState>{t("status.empty")}</EmptyState>;
    case "favorites":
      return data && data.favorites.length > 0 ? <ConnectionList items={data.favorites} withConnect /> : <EmptyState>{t("favorites.empty")}</EmptyState>;
    case "recent_connections":
      return data && data.recentConnections.length > 0 ? <ConnectionList items={data.recentConnections} withDate /> : <EmptyState>{t("recentConnections.empty")}</EmptyState>;
    case "transfers":
      return <Transfers />;
    case "recent_errors":
      return data && data.recentErrors.length > 0 ? <EventList events={data.recentErrors} /> : <EmptyState>{t("errors.empty")}</EmptyState>;
    case "recent_activity":
      return data && data.recentActivity.length > 0 ? <EventList events={data.recentActivity} /> : <EmptyState>{t("activity.empty")}</EmptyState>;
  }
}

/**
 * RF-MON-06: every server with a session, whether it is reachable, and the
 * latest monitor reading with its age (never presented as current).
 */
function ServerStatus() {
  const { t, i18n } = useTranslation("dashboard");
  const sessions = useData((s) => s.sessions);
  const connections = useData((s) => s.connections);
  const monitor = useMonitor((s) => s.entries);
  const navigate = useNavigate();
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const h = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(h);
  }, []);
  const rows = Object.values(sessions);
  if (rows.length === 0) return <EmptyState>{t("status.empty")}</EmptyState>;
  const pct = (v: number) => new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 0 }).format(v);
  return (
    <ul className="grid gap-2 md:grid-cols-2" data-server-status>
      {rows.map((s) => {
        const c = connections.find((x) => x.id === s.connectionId);
        const sample = monitor[s.id]?.last ?? null;
        const age = sample ? Math.max(0, Math.round((now - sample.takenAt) / 60_000)) : null;
        const cpu = sample?.cpu.state === "available" ? sample.cpu.value.usagePercent : null;
        const mem = sample?.memory.state === "available" ? (100 * sample.memory.value.usedBytes) / sample.memory.value.totalBytes : null;
        return (
          <li key={s.id} className="flex items-center gap-3 rounded-lg bg-bg px-3 py-2 text-sm">
            <Server className="size-4 shrink-0 text-primary" aria-hidden />
            <div className="min-w-0 flex-1">
              <p className="truncate font-medium">{c?.name ?? s.label}</p>
              <p className="text-xs text-muted">
                {sample
                  ? [cpu !== null ? t("status.cpu", { value: pct(cpu) }) : null, mem !== null ? t("status.memory", { value: pct(mem) }) : null, t("status.age", { count: age ?? 0 })]
                      .filter(Boolean)
                      .join(" · ")
                  : t("status.noMetrics")}
              </p>
            </div>
            <StateBadge state={s.state} />
          </li>
        );
      })}
      <li className="md:col-span-2">
        <button type="button" className="flex items-center gap-1 text-xs text-primary hover:underline" onClick={() => void navigate("/monitor")}>
          <Activity className="size-3" aria-hidden />
          {t("status.openMonitor")}
        </button>
      </li>
    </ul>
  );
}

function QuickActions() {
  const { t } = useTranslation("dashboard");
  const navigate = useNavigate();
  const actions: { to: string; icon: ReactNode; label: string }[] = [
    { to: "/connections?action=new", icon: <Plus className="size-4" aria-hidden />, label: t("quick.newConnection") },
    { to: "/connections?action=import", icon: <FileInput className="size-4" aria-hidden />, label: t("quick.importConfig") },
    { to: "/terminal", icon: <SquareTerminal className="size-4" aria-hidden />, label: t("quick.terminal") },
    { to: "/transfer", icon: <FolderSync className="size-4" aria-hidden />, label: t("quick.openTransfers") },
    { to: "/monitor", icon: <Activity className="size-4" aria-hidden />, label: t("quick.monitor") },
    { to: "/history", icon: <History className="size-4" aria-hidden />, label: t("quick.history") },
  ];
  return (
    <div className="flex flex-wrap gap-2">
      {actions.map((a) => (
        <Button key={a.to} icon={a.icon} onClick={() => void navigate(a.to)}>
          {a.label}
        </Button>
      ))}
    </div>
  );
}

function Transfers() {
  const { t, i18n } = useTranslation(["dashboard", "transfer"]);
  const transfers = useTransfers((s) => s.transfers);
  const navigate = useNavigate();
  const running = transfers.filter((x) => !isFinished(x));
  const recent = transfers.filter(isFinished).slice(-5).reverse();
  const items = [...running, ...recent].slice(0, 6);
  if (items.length === 0) return <EmptyState>{t("transfers.empty")}</EmptyState>;
  return (
    <ul className="flex flex-col gap-2" data-dashboard-transfers>
      {items.map((x) => {
        const pct = x.totalBytes > 0 ? Math.round((100 * x.doneBytes) / x.totalBytes) : 0;
        return (
          <li key={x.id}>
            <button type="button" className="w-full text-left text-sm hover:text-primary" onClick={() => void navigate("/transfer")}>
              <p className="flex justify-between gap-2">
                <span className="truncate">{x.names.join(", ")}</span>
                <span className="shrink-0 text-xs text-muted">{t(`transfer:queue.state.${x.state}`)}</span>
              </p>
              <p className="text-xs text-muted">
                {isFinished(x) ? formatBytes(x.doneBytes, i18n.language) : t("transfers.progress", { pct, done: formatBytes(x.doneBytes, i18n.language), total: formatBytes(x.totalBytes, i18n.language) })}
              </p>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function ConnectionList({ items, withConnect = false, withDate = false }: { items: Connection[]; withConnect?: boolean; withDate?: boolean }) {
  const { t, i18n } = useTranslation("dashboard");
  const sessions = useData((s) => s.sessions);
  const navigate = useNavigate();
  const openTerm = useOpenTerminal();
  const fmt = new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "short" });
  return (
    <ul className="flex flex-col gap-2">
      {items.map((c) => (
        <li key={c.id} className="flex items-center gap-3 text-sm">
          <button type="button" className="min-w-0 flex-1 text-left hover:text-primary" onClick={() => void navigate(`/connections?id=${c.id}`)}>
            <p className="truncate font-medium">{c.name}</p>
            <p className="truncate text-xs text-muted">
              {withDate && c.lastConnectedAt ? fmt.format(new Date(c.lastConnectedAt)) : `${c.username}@${c.host}`}
            </p>
          </button>
          <StateBadge state={connectionState(sessionsFor(sessions, c.id))} />
          {withConnect && (
            <Button variant="ghost" onClick={() => openTerm(c)}>
              {t("favorites.connect")}
            </Button>
          )}
        </li>
      ))}
    </ul>
  );
}

function LiveSessions() {
  const sessions = useData((s) => s.sessions);
  return (
    <ul className="flex flex-col gap-2">
      {Object.values(sessions).map((s) => (
        <li key={s.id} className="flex items-center justify-between gap-2 text-sm">
          <span className="truncate">{s.label}</span>
          <StateBadge state={s.state} />
        </li>
      ))}
    </ul>
  );
}

function Stat({ icon, label, value }: { icon: React.ReactNode; label: string; value: number | undefined }) {
  return (
    <div className="rounded-lg bg-bg p-4">
      <dt className="flex items-center gap-2 text-xs text-muted">
        <span className="text-primary" aria-hidden>
          {icon}
        </span>
        {label}
      </dt>
      <dd className="mt-2 text-2xl font-semibold tabular-nums">{value ?? "—"}</dd>
    </div>
  );
}

const SEVERITY_DOT: Record<ActivityEvent["severity"], string> = {
  info: "bg-info",
  warning: "bg-warning",
  error: "bg-danger",
};

export function EventList({ events }: { events: ActivityEvent[] }) {
  const { t, i18n } = useTranslation("activity");
  const fmt = new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "short" });
  return (
    <ul className="flex flex-col gap-2.5">
      {events.map((e) => {
        const failed = typeof e.details["failed_attempts_before"] === "number" ? (e.details["failed_attempts_before"] as number) : 0;
        return (
          <li key={e.id} className="flex items-start gap-2.5 text-sm">
            <span className={`mt-1.5 size-2 shrink-0 rounded-full ${SEVERITY_DOT[e.severity]}`} aria-hidden />
            <div className="min-w-0">
              <p className="truncate">
                {i18n.exists(`activity:actions.${e.action}`) ? t(`actions.${e.action}`) : e.action}
                {failed > 0 && <span className="text-warning"> · {t("failedBefore", { count: failed })}</span>}
              </p>
              <p className="text-xs text-muted">{fmt.format(new Date(e.occurredAt))}</p>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
