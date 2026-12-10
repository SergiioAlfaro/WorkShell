import { Activity, Clock, Cpu, HardDrive, Info, Loader2, MemoryStick, MonitorOff, PlugZap, Server } from "lucide-react";
import { useEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import { useData } from "@/app/dataStore";
import { ensureSession } from "@/features/sessions/ensureSession";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { Metric } from "@/shared/ipc/bindings/Metric";
import type { MonitorEvent } from "@/shared/ipc/bindings/MonitorEvent";
import type { Problem } from "@/shared/ipc/bindings/Problem";
import type { Unavailable } from "@/shared/ipc/bindings/Unavailable";
import { api, toAppError } from "@/shared/ipc/client";
import { Channel } from "@tauri-apps/api/core";
import { formatBytes } from "@/shared/format";
import { Card, EmptyState } from "@/shared/ui/Card";
import { useErrorText } from "@/shared/ui/ErrorMessage";
import { groupColor } from "@/shared/ui/groupColors";
import { toast } from "@/shared/ui/toast";

import { CPU_WINDOW_MS, type CpuPoint, type MonitorEntry, isStale, useMonitor } from "./monitorStore";

function subscribeVisibility(cb: () => void) {
  document.addEventListener("visibilitychange", cb);
  return () => document.removeEventListener("visibilitychange", cb);
}
const isVisible = () => document.visibilityState !== "hidden";

/**
 * Samples every connected session while this view is shown and the window
 * is visible; leaving the view or hiding the window stops all sampling
 * (RF-MON-02). The backend chooses what runs on the server.
 */
function useSampling(sessionIds: string[]) {
  const visible = useSyncExternalStore(subscribeVisibility, isVisible);
  const apply = useMonitor((s) => s.apply);
  const key = visible ? [...sessionIds].sort().join(",") : "";
  useEffect(() => {
    if (!key) return;
    const ids = key.split(",");
    for (const sid of ids) {
      const ch = new Channel<MonitorEvent>();
      ch.onmessage = (ev) => apply(sid, ev);
      api.monitorStart(sid, false, ch).catch((e) => apply(sid, { type: "probe_failed", code: toAppError(e).code, at: Date.now() }));
    }
    return () => {
      for (const sid of ids) void api.monitorStop(sid).catch(() => undefined);
    };
  }, [key, apply]);
  return visible;
}

function useNow(stepMs: number) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const h = window.setInterval(() => setNow(Date.now()), stepMs);
    return () => window.clearInterval(h);
  }, [stepMs]);
  return now;
}

/** Remote Monitor (UI_UX §3.8): one card per server with a live session. */
export function MonitorPage() {
  const { t } = useTranslation("monitor");
  const errorText = useErrorText();
  const connections = useData((s) => s.connections);
  const sessions = useData((s) => s.sessions);
  const [intervalS, setIntervalS] = useState(5);
  const [connecting, setConnecting] = useState<string | null>(null);

  useEffect(() => {
    api.settingsGet().then((s) => setIntervalS(s.monitorIntervalSeconds), () => undefined);
  }, []);

  const live = useMemo(() => Object.values(sessions).filter((s) => s.state === "connected"), [sessions]);
  const visible = useSampling(live.map((s) => s.id));
  const now = useNow(1000);
  const watched = new Set(live.map((s) => s.connectionId));
  const others = connections.filter((c) => !watched.has(c.id));

  const connect = async (id: string) => {
    setConnecting(id);
    try {
      await ensureSession(id);
    } catch (e) {
      toast({ tone: "error", title: t("connectFailed"), body: errorText(toAppError(e)) ?? undefined });
    } finally {
      setConnecting(null);
    }
  };

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-4" data-monitor-page>
      <header className="flex flex-wrap items-center justify-between gap-3">
        <p className="flex items-center gap-2 text-sm text-muted">
          <Activity className="size-4 text-primary" aria-hidden />
          {visible ? t("every", { count: intervalS }) : t("paused")}
        </p>
        <label className="flex items-center gap-2 text-sm">
          <span className="text-muted">{t("add")}</span>
          <select
            className="h-9 rounded-md border border-control bg-surface px-2 text-sm"
            value=""
            disabled={connecting !== null || others.length === 0}
            onChange={(e) => e.target.value && void connect(e.target.value)}
            data-monitor-connect
          >
            <option value="">{others.length ? t("choose") : t("allWatched")}</option>
            {others.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name} ({c.username}@{c.host})
              </option>
            ))}
          </select>
          {connecting && <Loader2 className="size-4 animate-spin text-muted" aria-label={t("connecting")} />}
        </label>
      </header>

      {live.length === 0 ? (
        <Card>
          <EmptyState icon={<MonitorOff className="size-8" aria-hidden />}>{t("empty")}</EmptyState>
        </Card>
      ) : (
        <div className="grid gap-4 lg:grid-cols-2">
          {live.map((s) => (
            <ServerCard
              key={s.id}
              sessionId={s.id}
              label={s.label}
              connection={connections.find((c) => c.id === s.connectionId)}
              now={now}
              intervalMs={intervalS * 1000}
            />
          ))}
        </div>
      )}
    </div>
  );
}

const EMPTY_ENTRY: MonitorEntry = { last: null, cpu: [], failedAt: null, failCode: null, ended: false };

function ServerCard({
  sessionId,
  label,
  connection,
  now,
  intervalMs,
}: {
  sessionId: string;
  label: string;
  connection: Connection | undefined;
  now: number;
  intervalMs: number;
}) {
  const { t, i18n } = useTranslation("monitor");
  const entry = useMonitor((s) => s.entries[sessionId]) ?? EMPTY_ENTRY;
  const group = useData((s) => s.groups.find((g) => g.id === connection?.groupId));
  const s = entry.last;
  const stale = isStale(entry, now, intervalMs);
  const age = s ? Math.max(0, Math.round((now - s.takenAt) / 1000)) : 0;
  const lang = i18n.language;
  const sys = s?.system.state === "available" ? s.system.value : null;

  return (
    <section
      className="flex flex-col gap-4 rounded-xl border border-border bg-surface p-5"
      style={{ borderLeft: `4px solid ${groupColor(group?.color)}` }}
      data-monitor-card={sessionId}
      data-stale={stale ? "true" : "false"}
      aria-busy={!s}
    >
      <header className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 className="flex items-center gap-2 font-semibold">
            <Server className="size-4 shrink-0 text-primary" aria-hidden />
            <span className="truncate">{connection?.name ?? label}</span>
          </h2>
          <p className="truncate text-xs text-muted" data-monitor-system>
            {sys ? [sys.os ?? sys.kernel, sys.os ? sys.kernel : null, sys.arch, sys.hostname].filter(Boolean).join(" · ") : label}
          </p>
        </div>
        <p className="shrink-0 text-right text-xs" data-monitor-age>
          {!s ? (
            <span className="flex items-center gap-1 text-muted">
              <Loader2 className="size-3 animate-spin" aria-hidden />
              {t("waiting")}
            </span>
          ) : stale ? (
            <span className="font-medium text-warning">{entry.ended ? t("ended") : t("old", { count: age })}</span>
          ) : (
            <span className="text-muted">{t("updated", { count: age })}</span>
          )}
        </p>
      </header>

      {s && (
        <div className={`grid gap-4 sm:grid-cols-2 ${stale ? "opacity-55" : ""}`}>
          <Block icon={<Cpu className="size-4" aria-hidden />} title={t("cpu.title")} metric={s.cpu} kind="cpu">
            {(v) => (
              <div className="flex flex-col gap-2">
                <p className="text-2xl font-semibold tabular-nums" data-monitor-value="cpu">
                  {t("cpu.percent", { value: new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }).format(v.usagePercent) })}
                  <span className="ml-2 text-xs font-normal text-muted">{t("cpu.cores", { count: v.cores })}</span>
                </p>
                <Sparkline points={entry.cpu} now={s.takenAt} label={t("cpu.chart")} />
              </div>
            )}
          </Block>
          <Block icon={<MemoryStick className="size-4" aria-hidden />} title={t("memory.title")} metric={s.memory} kind="memory">
            {(m) => (
              <div className="flex flex-col gap-2">
                <p className="text-sm tabular-nums" data-monitor-value="memory">
                  {t("memory.used", { used: formatBytes(m.usedBytes, lang), total: formatBytes(m.totalBytes, lang) })}
                </p>
                <Bar value={m.usedBytes} total={m.totalBytes} label={t("memory.title")} />
                <p className="text-xs text-muted">
                  {t("memory.available", { value: formatBytes(m.availableBytes, lang) })}
                  {m.swapTotalBytes !== null && m.swapTotalBytes > 0 && m.swapUsedBytes !== null
                    ? ` · ${t("memory.swap", { used: formatBytes(m.swapUsedBytes, lang), total: formatBytes(m.swapTotalBytes, lang) })}`
                    : ""}
                </p>
              </div>
            )}
          </Block>
          <Block icon={<HardDrive className="size-4" aria-hidden />} title={t("disks.title")} metric={s.disks} kind="disks" wide>
            {(disks) =>
              disks.length === 0 ? (
                <p className="text-sm text-muted">{t("disks.none")}</p>
              ) : (
                <ul className="flex flex-col gap-2" data-monitor-value="disks">
                  {disks.slice(0, 8).map((d) => (
                    <li key={d.mountPoint} className="flex flex-col gap-1">
                      <div className="flex justify-between gap-2 text-xs">
                        <span className="truncate font-mono" title={d.filesystem}>
                          {d.mountPoint}
                        </span>
                        <span className="shrink-0 tabular-nums text-muted">
                          {t("disks.used", { used: formatBytes(d.usedBytes, lang), total: formatBytes(d.totalBytes, lang) })}
                        </span>
                      </div>
                      <Bar value={d.usedBytes} total={d.usedBytes + d.availableBytes} label={d.mountPoint} />
                    </li>
                  ))}
                  {disks.length > 8 && <li className="text-xs text-muted">{t("disks.more", { count: disks.length - 8 })}</li>}
                </ul>
              )
            }
          </Block>
          <Block icon={<Clock className="size-4" aria-hidden />} title={t("uptime.title")} metric={s.uptimeSeconds} kind="uptime">
            {(sec) => (
              <p className="text-sm tabular-nums" data-monitor-value="uptime">
                {formatUptime(sec, t)}
              </p>
            )}
          </Block>
          <Block icon={<Activity className="size-4" aria-hidden />} title={t("load.title")} metric={s.load} kind="load">
            {(l) => (
              <p className="text-sm tabular-nums" data-monitor-value="load" title={t("load.hint")}>
                {l.map((x) => new Intl.NumberFormat(lang, { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(x)).join("  ")}
              </p>
            )}
          </Block>
          {s.system.state !== "available" && (
            <Block icon={<Info className="size-4" aria-hidden />} title={t("system.title")} metric={s.system} kind="system" wide>
              {() => null}
            </Block>
          )}
        </div>
      )}
      {entry.failedAt !== null && !entry.ended && (
        <p className="flex items-center gap-2 text-xs text-warning" role="status">
          <PlugZap className="size-3" aria-hidden />
          {t("probeFailed")}
        </p>
      )}
    </section>
  );
}

function formatUptime(sec: number, t: TFunction<"monitor">): string {
  const d = Math.floor(sec / 86400);
  const h = Math.floor(sec / 3600) % 24;
  const m = Math.floor(sec / 60) % 60;
  if (d > 0) return t("uptime.dh", { d, h });
  if (h > 0) return t("uptime.hm", { h, m });
  return t("uptime.m", { m });
}

function Block<T>({
  icon,
  title,
  metric,
  kind,
  wide = false,
  children,
}: {
  icon: ReactNode;
  title: string;
  metric: Metric<T>;
  kind: string;
  wide?: boolean;
  children: (v: T) => ReactNode;
}) {
  const { t } = useTranslation("monitor");
  return (
    <div className={`flex flex-col gap-2 ${wide ? "sm:col-span-2" : ""}`} data-metric={kind} data-metric-state={metric.state}>
      <h3 className="flex items-center gap-2 text-xs font-semibold tracking-wide text-muted uppercase">
        <span className="text-primary">{icon}</span>
        {title}
      </h3>
      {metric.state === "available" ? (
        children(metric.value)
      ) : metric.state === "pending" ? (
        <p className="text-sm text-muted">{t("calculating")}</p>
      ) : (
        <div className="flex flex-col gap-1" data-metric-unavailable>
          <p className="flex items-center gap-1 text-sm font-medium">
            <Info className="size-4 text-info" aria-hidden />
            {t("unavailable")}
          </p>
          <ul className="flex flex-col gap-0.5 text-xs text-muted" data-metric-reason>
            {reasons(metric.reason, t).map((r) => (
              <li key={r}>{r}</li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

function problemText(p: Problem, t: TFunction<"monitor">): string {
  return p.kind === "failed" ? t("problem.failed", { code: p.code }) : t(`problem.${p.kind}`);
}

function reasons(u: Unavailable, t: TFunction<"monitor">): string[] {
  switch (u.kind) {
    case "sources":
      return u.attempts.map((a) => t("problem.line", { source: a.label, problem: problemText(a.problem, t) }));
    case "not_linux":
      return [t("problem.notLinux", { system: u.system })];
    case "unsupported_server":
      return [t("problem.unsupported")];
  }
}

function Bar({ value, total, label }: { value: number; total: number; label: string }) {
  const pct = total > 0 ? Math.min(100, (value / total) * 100) : 0;
  return (
    <div
      className="h-2 w-full overflow-hidden rounded-full bg-primary-subtle"
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(pct)}
    >
      <div className={`h-full rounded-full ${pct >= 90 ? "bg-danger" : "bg-primary"}`} style={{ width: `${pct}%` }} />
    </div>
  );
}

/** CPU over the last five minutes; gaps (paused, failed probes) stay gaps. */
function Sparkline({ points, now, label }: { points: CpuPoint[]; now: number; label: string }) {
  const W = 300;
  const H = 56;
  const start = now - CPU_WINDOW_MS;
  const x = (t: number) => ((t - start) / CPU_WINDOW_MS) * W;
  const y = (v: number) => H - (Math.max(0, Math.min(100, v)) / 100) * H;
  // Split where two points are more than 30 s apart.
  const runs: CpuPoint[][] = [];
  for (const p of points) {
    const run = runs.at(-1);
    const prev = run?.at(-1);
    if (run && prev && p.t - prev.t <= 30_000) run.push(p);
    else runs.push([p]);
  }
  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="h-14 w-full" role="img" aria-label={label} preserveAspectRatio="none" data-monitor-chart>
      <line x1="0" x2={W} y1={H / 2} y2={H / 2} className="stroke-border" strokeDasharray="3 3" strokeWidth="1" />
      {runs.map((run) => {
        const first = run[0] as CpuPoint;
        const last = run.at(-1) as CpuPoint;
        if (run.length === 1) return <circle key={first.t} cx={x(first.t)} cy={y(first.v)} r="2" className="fill-primary" />;
        const line = run.map((p) => `${x(p.t)},${y(p.v)}`).join(" ");
        return (
          <g key={first.t}>
            <polygon points={`${x(first.t)},${H} ${line} ${x(last.t)},${H}`} className="fill-primary/15" />
            <polyline points={line} className="fill-none stroke-primary" strokeWidth="2" vectorEffect="non-scaling-stroke" />
          </g>
        );
      })}
    </svg>
  );
}
