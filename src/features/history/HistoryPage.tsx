import { ArrowDown, ArrowUp, Download, Eraser, FilterX, History as HistoryIcon, Loader2, Search, SquareTerminal, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { ActivityCategory } from "@/shared/ipc/bindings/ActivityCategory";
import type { ActivityEvent } from "@/shared/ipc/bindings/ActivityEvent";
import type { ActivityQuery } from "@/shared/ipc/bindings/ActivityQuery";
import type { ActivitySortColumn } from "@/shared/ipc/bindings/ActivitySortColumn";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { CommandHistory } from "@/shared/ipc/bindings/CommandHistory";
import type { ExportFormat } from "@/shared/ipc/bindings/ExportFormat";
import type { Outcome } from "@/shared/ipc/bindings/Outcome";
import { api, toAppError } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { ErrorMessage, useErrorText } from "@/shared/ui/ErrorMessage";
import { toast } from "@/shared/ui/toast";

const CATEGORIES: ActivityCategory[] = ["connection", "authentication", "host_key", "transfer", "file_operation", "security", "application", "error"];
const OUTCOMES: Outcome[] = ["success", "failure", "cancelled"];
const PAGE = 100;
const TABS = ["activity", "commands"] as const;
const FORMATS: ExportFormat[] = ["csv", "json"];

function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const h = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(h);
  }, [value, ms]);
  return v;
}

/** `YYYY-MM-DD` (local) to the start or the end of that day. */
function dayMs(d: string, end: boolean): number | null {
  if (!d) return null;
  const [y, m, day] = d.split("-").map(Number);
  if (!y || !m || !day) return null;
  return end ? new Date(y, m - 1, day, 23, 59, 59, 999).getTime() : new Date(y, m - 1, day).getTime();
}

/** History (UI_UX §3.9): activity and, if enabled, the command history. */
export function HistoryPage() {
  const { t } = useTranslation("history");
  const [tab, setTab] = useState<"activity" | "commands">("activity");
  return (
    <div className="mx-auto flex h-full max-w-7xl flex-col gap-4" data-history-page>
      <div role="tablist" aria-label={t("tabs.label")} className="flex gap-1 border-b border-border">
        {TABS.map((k) => (
          <button
            key={k}
            role="tab"
            type="button"
            aria-selected={tab === k}
            data-history-tab={k}
            onClick={() => setTab(k)}
            className={`-mb-px flex items-center gap-2 border-b-2 px-4 py-2 text-sm font-medium ${tab === k ? "border-primary text-text" : "border-transparent text-muted hover:text-text"}`}
          >
            {k === "activity" ? <HistoryIcon className="size-4" aria-hidden /> : <SquareTerminal className="size-4" aria-hidden />}
            {t(`tabs.${k}`)}
          </button>
        ))}
      </div>
      {tab === "activity" ? <ActivityView /> : <CommandsView />}
    </div>
  );
}

interface Loaded {
  key: string;
  total: number;
  events: ActivityEvent[];
  error: AppError | null;
}

function ActivityView() {
  const { t, i18n } = useTranslation(["history", "activity"]);
  const errorText = useErrorText();
  const [text, setText] = useState("");
  const [categories, setCategories] = useState<ActivityCategory[]>([]);
  const [outcome, setOutcome] = useState<Outcome | "">("");
  const [server, setServer] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [sort, setSort] = useState<ActivitySortColumn>("occurred_at");
  const [ascending, setAscending] = useState(false);
  const [servers, setServers] = useState<string[]>([]);
  const [reload, setReload] = useState(0);
  const [loaded, setLoaded] = useState<Loaded>({ key: "", total: 0, events: [], error: null });
  const [more, setMore] = useState(false);
  const [detail, setDetail] = useState<ActivityEvent | null>(null);
  const [exporting, setExporting] = useState(false);
  const [clearing, setClearing] = useState(false);
  const search = useDebounced(text, 250);

  const query: ActivityQuery = useMemo(
    () => ({
      text: search.trim(),
      categories,
      outcomes: outcome ? [outcome] : [],
      server: server || null,
      from: dayMs(from, false),
      to: dayMs(to, true),
      sort,
      ascending,
      offset: 0,
      limit: PAGE,
    }),
    [search, categories, outcome, server, from, to, sort, ascending],
  );
  const key = JSON.stringify(query) + reload;
  const loading = loaded.key !== key;

  useEffect(() => {
    let alive = true;
    api.activityQuery(query).then(
      (p) => alive && setLoaded({ key, total: p.total, events: p.events, error: null }),
      (e) => alive && setLoaded({ key, total: 0, events: [], error: toAppError(e) }),
    );
    return () => {
      alive = false;
    };
  }, [query, key]);

  useEffect(() => {
    api.activityServers().then(setServers, () => undefined);
  }, [reload]);

  const loadMore = useCallback(async () => {
    if (more || loaded.events.length >= loaded.total || loaded.key !== key) return;
    setMore(true);
    try {
      const p = await api.activityQuery({ ...query, offset: loaded.events.length });
      setLoaded((l) => (l.key === key ? { ...l, total: p.total, events: [...l.events, ...p.events] } : l));
    } finally {
      setMore(false);
    }
  }, [more, loaded, key, query]);

  // Next page when the end of the list scrolls into view.
  const sentinel = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const el = sentinel.current;
    if (!el) return;
    const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && void loadMore(), { rootMargin: "200px" });
    io.observe(el);
    return () => io.disconnect();
  }, [loadMore]);

  const filtered = text || categories.length || outcome || server || from || to;
  const resetFilters = () => {
    setText("");
    setCategories([]);
    setOutcome("");
    setServer("");
    setFrom("");
    setTo("");
  };
  const toggleCategory = (c: ActivityCategory) => setCategories((cs) => (cs.includes(c) ? cs.filter((x) => x !== c) : [...cs, c]));
  const sortBy = (c: ActivitySortColumn) => {
    if (sort === c) setAscending((a) => !a);
    else {
      setSort(c);
      setAscending(c !== "occurred_at" && c !== "duration");
    }
  };
  const fmt = new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "medium" });
  const actionLabel = (a: string) => (i18n.exists(`activity:actions.${a}`) ? t(`activity:actions.${a}`) : a);

  const columns: { key: ActivitySortColumn; label: string }[] = [
    { key: "occurred_at", label: t("columns.date") },
    { key: "category", label: t("columns.category") },
    { key: "action", label: t("columns.action") },
    { key: "server", label: t("columns.server") },
    { key: "outcome", label: t("columns.outcome") },
    { key: "duration", label: t("columns.duration") },
  ];

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex min-w-60 flex-1 flex-col gap-1 text-xs font-medium text-muted">
          {t("filters.search")}
          <span className="relative">
            <Search className="pointer-events-none absolute top-2.5 left-2.5 size-4 text-muted" aria-hidden />
            <input
              type="search"
              value={text}
              onChange={(e) => setText(e.target.value)}
              placeholder={t("filters.searchPlaceholder")}
              maxLength={200}
              className="h-9 w-full rounded-md border border-control bg-surface pr-2 pl-8 text-sm text-text"
              data-history-search
            />
          </span>
        </label>
        <label className="flex flex-col gap-1 text-xs font-medium text-muted">
          {t("filters.server")}
          <select value={server} onChange={(e) => setServer(e.target.value)} className="h-9 max-w-64 rounded-md border border-control bg-surface px-2 text-sm text-text" data-history-server>
            <option value="">{t("filters.allServers")}</option>
            {servers.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs font-medium text-muted">
          {t("filters.outcome")}
          <select value={outcome} onChange={(e) => setOutcome(e.target.value as Outcome | "")} className="h-9 rounded-md border border-control bg-surface px-2 text-sm text-text" data-history-outcome>
            <option value="">{t("filters.allOutcomes")}</option>
            {OUTCOMES.map((o) => (
              <option key={o} value={o}>
                {t(`outcomes.${o}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-xs font-medium text-muted">
          {t("filters.from")}
          <input type="date" value={from} max={to || undefined} onChange={(e) => setFrom(e.target.value)} className="h-9 rounded-md border border-control bg-surface px-2 text-sm text-text" />
        </label>
        <label className="flex flex-col gap-1 text-xs font-medium text-muted">
          {t("filters.to")}
          <input type="date" value={to} min={from || undefined} onChange={(e) => setTo(e.target.value)} className="h-9 rounded-md border border-control bg-surface px-2 text-sm text-text" />
        </label>
        <div className="ml-auto flex gap-2">
          <Button icon={<Download className="size-4" aria-hidden />} onClick={() => setExporting(true)} data-history-export>
            {t("export.button")}
          </Button>
          <Button variant="danger" icon={<Eraser className="size-4" aria-hidden />} onClick={() => setClearing(true)} data-history-clear>
            {t("clear.button")}
          </Button>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2" role="group" aria-label={t("filters.categories")}>
        {CATEGORIES.map((c) => (
          <button
            key={c}
            type="button"
            aria-pressed={categories.includes(c)}
            onClick={() => toggleCategory(c)}
            data-history-category={c}
            className={`rounded-full border px-3 py-1 text-xs ${categories.includes(c) ? "border-primary bg-primary-subtle font-medium text-text" : "border-border text-muted hover:text-text"}`}
          >
            {t(`categories.${c}`)}
          </button>
        ))}
        {filtered ? (
          <button type="button" onClick={resetFilters} className="flex items-center gap-1 text-xs text-primary hover:underline">
            <FilterX className="size-3" aria-hidden />
            {t("filters.reset")}
          </button>
        ) : null}
        <span className="ml-auto text-xs text-muted" data-history-total={loading ? "" : loaded.total} aria-live="polite">
          {loading ? <Loader2 className="size-3 animate-spin" aria-label={t("loading")} /> : t("total", { count: loaded.total })}
        </span>
      </div>

      <ErrorMessage error={loaded.error} />
      <div className="min-h-0 flex-1 overflow-auto rounded-xl border border-border bg-surface">
        <table className="w-full border-collapse text-sm">
          <thead className="sticky top-0 z-10 bg-surface-raised text-left text-xs text-muted">
            <tr>
              {columns.map((c) => (
                <th key={c.key} scope="col" aria-sort={sort === c.key ? (ascending ? "ascending" : "descending") : "none"} className="border-b border-border px-3 py-2 font-medium">
                  <button type="button" onClick={() => sortBy(c.key)} className="flex items-center gap-1 hover:text-text" data-history-sort={c.key}>
                    {c.label}
                    {sort === c.key && (ascending ? <ArrowUp className="size-3" aria-hidden /> : <ArrowDown className="size-3" aria-hidden />)}
                  </button>
                </th>
              ))}
            </tr>
          </thead>
          <tbody className={loading ? "opacity-60" : ""}>
            {loaded.events.map((e) => (
              <tr
                key={e.id}
                tabIndex={0}
                onClick={() => setDetail(e)}
                onKeyDown={(k) => k.key === "Enter" && setDetail(e)}
                className="cursor-pointer border-b border-border/60 hover:bg-primary-subtle focus-visible:bg-primary-subtle focus-visible:outline-none"
                data-history-row={e.id}
                data-action={e.action}
              >
                <td className="px-3 py-2 whitespace-nowrap tabular-nums text-muted">{fmt.format(new Date(e.occurredAt))}</td>
                <td className="px-3 py-2 whitespace-nowrap">{t(`categories.${e.category}`)}</td>
                <td className="px-3 py-2">{actionLabel(e.action)}</td>
                <td className="max-w-72 truncate px-3 py-2" title={e.connectionLabel ?? undefined}>
                  {e.connectionLabel ?? ""}
                </td>
                <td className="px-3 py-2 whitespace-nowrap">
                  <OutcomeBadge outcome={e.outcome} />
                </td>
                <td className="px-3 py-2 whitespace-nowrap tabular-nums text-muted">{e.durationMs !== null ? t("ms", { value: e.durationMs }) : ""}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {!loading && loaded.events.length === 0 && !loaded.error && <p className="p-8 text-center text-sm text-muted">{filtered ? t("emptyFiltered") : t("empty")}</p>}
        <div ref={sentinel} className="flex h-8 items-center justify-center">
          {more && <Loader2 className="size-4 animate-spin text-muted" aria-label={t("loading")} />}
        </div>
      </div>

      {detail && <DetailDialog event={detail} onClose={() => setDetail(null)} actionLabel={actionLabel} />}
      {exporting && <ExportDialog query={query} onClose={() => setExporting(false)} />}
      {clearing && (
        <ClearDialog
          server={server}
          onClose={() => setClearing(false)}
          onCleared={(n) => {
            toast({ tone: "success", title: t("clear.done", { count: n }) });
            setReload((r) => r + 1);
            setServer("");
          }}
          onError={(e) => toast({ tone: "error", title: t("clear.button"), body: errorText(e) ?? undefined })}
        />
      )}
    </div>
  );
}

function OutcomeBadge({ outcome }: { outcome: Outcome }) {
  const { t } = useTranslation("history");
  const tone = outcome === "success" ? "text-info" : outcome === "failure" ? "text-danger" : "text-warning";
  return <span className={`text-xs font-medium ${tone}`}>{t(`outcomes.${outcome}`)}</span>;
}

function DetailDialog({ event, onClose, actionLabel }: { event: ActivityEvent; onClose: () => void; actionLabel: (a: string) => string }) {
  const { t, i18n } = useTranslation("history");
  const [fresh, setFresh] = useState<ActivityEvent | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  useEffect(() => {
    api.activityGet(event.id).then(setFresh, (e) => setError(toAppError(e)));
  }, [event.id]);
  const e = fresh ?? event;
  const fmt = new Intl.DateTimeFormat(i18n.language, { dateStyle: "full", timeStyle: "medium" });
  const rows: [string, string][] = [
    [t("detail.date"), fmt.format(new Date(e.occurredAt))],
    [t("columns.category"), t(`categories.${e.category}`)],
    [t("columns.action"), `${actionLabel(e.action)} (${e.action})`],
    [t("detail.severity"), t(`severities.${e.severity}`)],
    [t("columns.outcome"), t(`outcomes.${e.outcome}`)],
    [t("columns.server"), e.connectionLabel ?? ""],
    [t("columns.duration"), e.durationMs !== null ? t("ms", { value: e.durationMs }) : ""],
    [t("detail.session"), e.sessionId ?? ""],
    [t("detail.transfer"), e.transferId ?? ""],
  ];
  const details = Object.entries(e.details);
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={t("detail.title")} size="lg">
      <ErrorMessage error={error} />
      <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2 text-sm" data-history-detail>
        {rows
          .filter(([, v]) => v)
          .map(([k, v]) => (
            <div key={k} className="contents">
              <dt className="text-muted">{k}</dt>
              <dd className="break-all">{v}</dd>
            </div>
          ))}
      </dl>
      {details.length > 0 && (
        <>
          <h3 className="mt-5 mb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("detail.details")}</h3>
          <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-1 rounded-lg bg-bg p-3 font-mono text-xs">
            {details.map(([k, v]) => (
              <div key={k} className="contents">
                <dt className="text-muted">{k}</dt>
                <dd className="break-all whitespace-pre-wrap">{typeof v === "string" ? v : JSON.stringify(v, null, 1)}</dd>
              </div>
            ))}
          </dl>
        </>
      )}
    </Dialog>
  );
}

function ExportDialog({ query, onClose }: { query: ActivityQuery; onClose: () => void }) {
  const { t } = useTranslation(["history", "common"]);
  const errorText = useErrorText();
  const [format, setFormat] = useState<ExportFormat>("csv");
  const [withCommands, setWithCommands] = useState(false);
  const [commands, setCommands] = useState(0);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.commandHistory(null, "").then((h) => setCommands(h.stored), () => undefined);
  }, []);
  const run = async () => {
    setBusy(true);
    try {
      const r = await api.activityExport(format, query, withCommands && commands > 0);
      if (r) {
        toast({ tone: "success", title: t("export.done", { count: r.events }), body: r.commands ? t("export.doneCommands", { path: r.path, count: r.commands }) : r.path });
        onClose();
      }
    } catch (e) {
      toast({ tone: "error", title: t("export.button"), body: errorText(toAppError(e)) ?? undefined });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={t("export.title")}
      description={t("export.description")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("common:actions.cancel")}
          </Button>
          <Button variant="primary" busy={busy} onClick={() => void run()} data-export-run>
            {t("export.run")}
          </Button>
        </>
      }
    >
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t("export.format")}</legend>
        {FORMATS.map((f) => (
          <label key={f} className="flex items-center gap-2 text-sm">
            <input type="radio" name="format" checked={format === f} onChange={() => setFormat(f)} className="accent-primary" data-export-format={f} />
            {t(`export.${f}`)}
          </label>
        ))}
      </fieldset>
      <p className="mt-3 text-xs text-muted">{t("export.secrets")}</p>
      {commands > 0 && (
        <label className="mt-4 flex items-start gap-3 rounded-lg border border-warning/50 p-3 text-sm">
          <input type="checkbox" checked={withCommands} onChange={(e) => setWithCommands(e.target.checked)} className="mt-0.5 size-4 accent-primary" data-export-commands />
          <span>
            <span className="font-medium">{t("export.includeCommands", { count: commands })}</span>
            <span className="mt-0.5 block text-xs text-muted">{t("export.includeCommandsHint")}</span>
          </span>
        </label>
      )}
    </Dialog>
  );
}

function ClearDialog({
  server,
  onClose,
  onCleared,
  onError,
}: {
  server: string;
  onClose: () => void;
  onCleared: (n: number) => void;
  onError: (e: AppError) => void;
}) {
  const { t } = useTranslation(["history", "common"]);
  const [mode, setMode] = useState<"all" | "older" | "server">(server ? "server" : "older");
  const [before, setBefore] = useState("");
  const [busy, setBusy] = useState(false);
  const beforeMs = dayMs(before, false);
  const ready = mode === "all" || (mode === "older" && beforeMs !== null) || (mode === "server" && !!server);
  const run = async () => {
    setBusy(true);
    try {
      const scope = mode === "all" ? { kind: "all" as const } : mode === "older" ? { kind: "older_than" as const, before: beforeMs ?? 0 } : { kind: "server" as const, label: server };
      const n = await api.activityClear(scope);
      onCleared(n);
      onClose();
    } catch (e) {
      onError(toAppError(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      tone="danger"
      onOpenChange={(o) => !o && onClose()}
      title={t("clear.title")}
      description={t("clear.description")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} autoFocus>
            {t("common:actions.cancel")}
          </Button>
          <Button variant="danger" busy={busy} disabled={!ready} icon={<Trash2 className="size-4" aria-hidden />} onClick={() => void run()} data-clear-run>
            {t("clear.run")}
          </Button>
        </>
      }
    >
      <fieldset className="flex flex-col gap-3 text-sm">
        <legend className="sr-only">{t("clear.title")}</legend>
        <label className="flex items-center gap-2">
          <input type="radio" name="clear" checked={mode === "older"} onChange={() => setMode("older")} className="accent-primary" data-clear-mode="older" />
          {t("clear.older")}
          <input type="date" value={before} onChange={(e) => setBefore(e.target.value)} onFocus={() => setMode("older")} className="h-8 rounded-md border border-control bg-surface px-2 text-sm" aria-label={t("clear.olderDate")} data-clear-before />
        </label>
        <label className={`flex items-center gap-2 ${server ? "" : "opacity-50"}`}>
          <input type="radio" name="clear" disabled={!server} checked={mode === "server"} onChange={() => setMode("server")} className="accent-primary" data-clear-mode="server" />
          {server ? t("clear.server", { server }) : t("clear.serverHint")}
        </label>
        <label className="flex items-center gap-2">
          <input type="radio" name="clear" checked={mode === "all"} onChange={() => setMode("all")} className="accent-primary" data-clear-mode="all" />
          {t("clear.all")}
        </label>
      </fieldset>
    </Dialog>
  );
}

function CommandsView() {
  const { t, i18n } = useTranslation(["history", "common"]);
  const errorText = useErrorText();
  const [text, setText] = useState("");
  const [server, setServer] = useState("");
  const [reload, setReload] = useState(0);
  const [data, setData] = useState<{ key: string; history: CommandHistory | null; error: AppError | null }>({ key: "", history: null, error: null });
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const search = useDebounced(text, 250);
  const key = `${search}|${server}|${reload}`;

  useEffect(() => {
    let alive = true;
    api.commandHistory(server || null, search.trim()).then(
      (history) => alive && setData({ key, history, error: null }),
      (e) => alive && setData({ key, history: null, error: toAppError(e) }),
    );
    return () => {
      alive = false;
    };
  }, [search, server, key]);

  const h = data.history;
  const servers = useMemo(() => [...new Set(h?.entries.map((e) => e.server) ?? [])].sort(), [h]);
  const fmt = new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "medium" });
  const clear = async () => {
    setBusy(true);
    try {
      const n = await api.commandHistoryClear();
      toast({ tone: "success", title: t("commands.cleared", { count: n }) });
      setConfirm(false);
      setReload((r) => r + 1);
    } catch (e) {
      toast({ tone: "error", title: t("commands.clear"), body: errorText(toAppError(e)) ?? undefined });
    } finally {
      setBusy(false);
    }
  };

  if (data.error) return <ErrorMessage error={data.error} />;
  if (!h) return <Loader2 className="mx-auto size-5 animate-spin text-muted" aria-label={t("loading")} />;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3" data-commands-view>
      <p className="rounded-lg border border-border bg-surface p-3 text-sm text-muted" data-commands-state={h.enabled ? "on" : "off"}>
        {h.enabled ? t("commands.on") : t("commands.off")}{" "}
        <Link to="/settings" className="text-primary underline underline-offset-2">
          {t("commands.settings")}
        </Link>
      </p>
      {h.stored > 0 && (
        <div className="flex flex-wrap items-end gap-3">
          <label className="flex min-w-60 flex-1 flex-col gap-1 text-xs font-medium text-muted">
            {t("filters.search")}
            <input type="search" value={text} onChange={(e) => setText(e.target.value)} maxLength={200} className="h-9 rounded-md border border-control bg-surface px-2 text-sm text-text" data-commands-search />
          </label>
          <label className="flex flex-col gap-1 text-xs font-medium text-muted">
            {t("filters.server")}
            <select value={server} onChange={(e) => setServer(e.target.value)} className="h-9 max-w-64 rounded-md border border-control bg-surface px-2 text-sm text-text">
              <option value="">{t("filters.allServers")}</option>
              {servers.map((s) => (
                <option key={s} value={s}>
                  {s}
                </option>
              ))}
            </select>
          </label>
          <Button variant="danger" className="ml-auto" icon={<Trash2 className="size-4" aria-hidden />} onClick={() => setConfirm(true)} data-commands-clear>
            {t("commands.clear")}
          </Button>
        </div>
      )}
      {h.entries.length > 0 ? (
        <div className="min-h-0 flex-1 overflow-auto rounded-xl border border-border bg-surface">
          <p className="border-b border-border px-3 py-2 text-xs text-muted">{t("commands.approximate")}</p>
          <ul className="divide-y divide-border/60">
            {h.entries.map((e) => (
              <li key={e.id} className="flex items-baseline gap-4 px-3 py-2 text-sm" data-command-entry>
                <span className="shrink-0 text-xs tabular-nums text-muted">{fmt.format(new Date(e.recordedAt))}</span>
                <span className="w-48 shrink-0 truncate text-xs text-muted" title={e.server}>
                  {e.server}
                </span>
                <code className="min-w-0 flex-1 font-mono break-all whitespace-pre-wrap">{e.command}</code>
              </li>
            ))}
          </ul>
        </div>
      ) : (
        <p className="p-8 text-center text-sm text-muted">{h.stored > 0 ? t("emptyFiltered") : t("commands.empty")}</p>
      )}
      {confirm && (
        <Dialog
          open
          tone="danger"
          onOpenChange={(o) => !o && setConfirm(false)}
          title={t("commands.clearTitle")}
          description={t("commands.clearDescription", { count: h.stored })}
          footer={
            <>
              <Button variant="ghost" onClick={() => setConfirm(false)} autoFocus>
                {t("common:actions.cancel")}
              </Button>
              <Button variant="danger" busy={busy} onClick={() => void clear()} data-commands-clear-run>
                {t("commands.clear")}
              </Button>
            </>
          }
        >
          <span />
        </Dialog>
      )}
    </div>
  );
}
