import {
  Copy,
  FileInput,
  FlaskConical,
  Layers,
  Pencil,
  Plug,
  PlugZap,
  Plus,
  Search,
  Server,
  ShieldAlert,
  SquareTerminal,
  Star,
  Trash2,
  Unplug,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate, useSearchParams } from "react-router";

import { sessionsFor, useData } from "@/app/dataStore";
import { openTerminal } from "@/features/terminal/terminalStore";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { Group } from "@/shared/ipc/bindings/Group";
import type { SessionInfo } from "@/shared/ipc/bindings/SessionInfo";
import type { SessionRecord } from "@/shared/ipc/bindings/SessionRecord";
import { openSession } from "@/features/sessions/ensureSession";
import { api } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { EmptyState } from "@/shared/ui/Card";
import { Dialog } from "@/shared/ui/Dialog";
import { useErrorText } from "@/shared/ui/ErrorMessage";
import { groupColor } from "@/shared/ui/groupColors";
import { toast } from "@/shared/ui/toast";

import { ConnectionForm } from "./ConnectionForm";
import { DeleteDialog, DuplicateDialog, GroupDialog, ImportDialog, TestDialog, target } from "./dialogs";

type Filter = { kind: "all" } | { kind: "favorites" } | { kind: "ungrouped" } | { kind: "group"; id: string };
type Modal =
  | { kind: "form"; connection?: Connection }
  | { kind: "delete" | "duplicate" | "test"; connection: Connection }
  | { kind: "group"; group?: Group }
  | { kind: "deleteGroup"; group: Group }
  | { kind: "import" }
  | null;

/** Session state of a connection: the "best" live session wins. */
export function connectionState(sessions: SessionInfo[]): SessionInfo["state"] | "idle" {
  if (sessions.some((s) => s.state === "connected")) return "connected";
  if (sessions.some((s) => s.state === "connecting")) return "connecting";
  if (sessions.some((s) => s.state === "disconnected")) return "disconnected";
  return "idle";
}

const STATE_DOT: Record<string, string> = {
  connected: "bg-success",
  connecting: "bg-info animate-pulse",
  disconnected: "bg-warning",
  idle: "bg-border",
};

export function StateBadge({ state }: { state: string }) {
  const { t } = useTranslation("connections");
  return (
    <span className="flex items-center gap-1.5 text-xs text-muted">
      <span className={`size-2 rounded-full ${STATE_DOT[state] ?? "bg-border"}`} aria-hidden />
      {t(`state.${state}`)}
    </span>
  );
}

export async function connect(c: Connection) {
  try {
    await openSession(c.id);
  } catch (e) {
    toast({ tone: "error", title: c.name, body: (e as { code?: string }).code });
  }
}

/** Opens a terminal tab for the connection and shows it (reuses a live session). */
export function useOpenTerminal() {
  const navigate = useNavigate();
  return (c: Connection) => {
    void navigate("/terminal");
    void openTerminal(c.id);
  };
}

export function ConnectionsPage() {
  const { t } = useTranslation(["connections", "common"]);
  const openTerm = useOpenTerminal();
  const { connections, groups, sessions, loaded, refresh, upsertConnection, removeConnection } = useData();
  const [params, setParams] = useSearchParams();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>({ kind: "all" });
  // Quick actions from the Dashboard open a dialog on arrival: ?action=new | import
  const [modal, setModal] = useState<Modal>(() => {
    const action = params.get("action");
    return action === "new" ? { kind: "form" } : action === "import" ? { kind: "import" } : null;
  });
  const selectedId = params.get("id");

  useEffect(() => {
    if (!loaded) void refresh();
  }, [loaded, refresh]);

  useEffect(() => {
    if (params.get("action")) setParams({}, { replace: true });
  }, [params, setParams]);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    return connections.filter((c) => {
      if (filter.kind === "favorites" && !c.isFavorite) return false;
      if (filter.kind === "ungrouped" && c.groupId) return false;
      if (filter.kind === "group" && c.groupId !== filter.id) return false;
      if (!q) return true;
      return [c.name, c.host, c.username, c.description].some((f) => f.toLowerCase().includes(q));
    });
  }, [connections, filter, query]);

  const selected = connections.find((c) => c.id === selectedId) ?? null;
  const select = (id: string | null) => setParams(id ? { id } : {}, { replace: true });

  const toggleFavorite = async (c: Connection) => upsertConnection(await api.connectionSetFavorite(c.id, !c.isFavorite));

  return (
    <div className="-m-6 flex h-[calc(100%+3rem)] min-h-0">
      <GroupsPanel
        groups={groups}
        connections={connections}
        filter={filter}
        onFilter={setFilter}
        onNew={() => setModal({ kind: "group" })}
        onEdit={(g) => setModal({ kind: "group", group: g })}
        onDelete={(g) => setModal({ kind: "deleteGroup", group: g })}
      />

      <section className="flex min-w-0 flex-1 flex-col border-r border-border">
        <div className="flex flex-wrap items-center gap-2 border-b border-border p-4">
          <label className="relative min-w-56 flex-1">
            <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted" aria-hidden />
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t("toolbar.search")}
              aria-label={t("toolbar.search")}
              className="h-9 w-full rounded-lg border border-control bg-surface pr-3 pl-9 text-sm"
            />
          </label>
          <Button icon={<FileInput className="size-4" aria-hidden />} onClick={() => setModal({ kind: "import" })}>
            {t("toolbar.import")}
          </Button>
          <Button variant="primary" icon={<Plus className="size-4" aria-hidden />} onClick={() => setModal({ kind: "form" })}>
            {t("toolbar.new")}
          </Button>
        </div>
        <p className="px-4 pt-3 text-xs text-muted">{t("toolbar.count", { count: visible.length })}</p>
        <ul className="min-h-0 flex-1 overflow-y-auto p-2" aria-label={t("title")} data-connection-list>
          {visible.map((c) => {
            const g = groups.find((x) => x.id === c.groupId);
            const st = connectionState(sessionsFor(sessions, c.id));
            const selected = c.id === selectedId;
            return (
              <li key={c.id}>
                {/* A list of buttons, not a listbox: each row holds two controls
                    (favourite and select), which a listbox option may not. */}
                <div
                  className={`group flex items-center gap-3 rounded-lg border-l-4 px-3 py-2.5 ${selected ? "bg-primary-subtle" : "hover:bg-primary-subtle/60"}`}
                  style={{ borderLeftColor: groupColor(g?.color) }}
                >
                  <button
                    type="button"
                    onClick={() => void toggleFavorite(c)}
                    aria-label={c.isFavorite ? t("list.unfavorite") : t("list.favorite")}
                    aria-pressed={c.isFavorite}
                    title={c.isFavorite ? t("list.unfavorite") : t("list.favorite")}
                    className="-m-1 grid size-7 shrink-0 place-items-center rounded text-muted hover:text-warning"
                  >
                    <Star className={`size-4 ${c.isFavorite ? "fill-warning text-warning" : ""}`} aria-hidden />
                  </button>
                  <button
                    type="button"
                    className="flex min-w-0 flex-1 items-center gap-3 rounded text-left"
                    aria-current={selected ? "true" : undefined}
                    onClick={() => select(c.id)}
                    onDoubleClick={() => openTerm(c)}
                    data-connection-row={c.id}
                  >
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-sm font-medium" title={c.name}>{c.name}</span>
                      <span className="block truncate font-mono text-xs text-muted" title={target(c)}>{target(c)}</span>
                    </span>
                    {g?.isSensitive && <ShieldAlert className="size-4 shrink-0 text-danger" aria-label={t("groups.sensitive")} />}
                    <StateBadge state={st} />
                  </button>
                </div>
              </li>
            );
          })}
          {visible.length === 0 && (
            <EmptyState icon={<Server className="size-8" />}>{connections.length === 0 ? t("list.empty") : t("list.emptyFilter")}</EmptyState>
          )}
        </ul>
      </section>

      <DetailPanel
        connection={selected}
        onEdit={(c) => setModal({ kind: "form", connection: c })}
        onDelete={(c) => setModal({ kind: "delete", connection: c })}
        onDuplicate={(c) => setModal({ kind: "duplicate", connection: c })}
        onTest={(c) => setModal({ kind: "test", connection: c })}
      />

      {modal?.kind === "form" && (
        <ConnectionForm
          connection={modal.connection}
          onClose={() => setModal(null)}
          onSaved={(c) => {
            upsertConnection(c);
            void refresh();
            select(c.id);
            setModal(null);
          }}
        />
      )}
      {modal?.kind === "delete" && (
        <DeleteDialog
          connection={modal.connection}
          onClose={() => setModal(null)}
          onDeleted={() => {
            removeConnection(modal.connection.id);
            void refresh();
            select(null);
            setModal(null);
          }}
        />
      )}
      {modal?.kind === "duplicate" && (
        <DuplicateDialog
          connection={modal.connection}
          onClose={() => setModal(null)}
          onDone={(c) => {
            upsertConnection(c);
            select(c.id);
            setModal(null);
          }}
        />
      )}
      {modal?.kind === "test" && <TestDialog connection={modal.connection} onClose={() => setModal(null)} />}
      {modal?.kind === "group" && <GroupDialog group={modal.group} onClose={() => setModal(null)} />}
      {modal?.kind === "deleteGroup" && <DeleteGroupDialog group={modal.group} onClose={() => setModal(null)} onDone={() => setFilter({ kind: "all" })} />}
      {modal?.kind === "import" && <ImportDialog onClose={() => setModal(null)} />}
    </div>
  );
}

function GroupsPanel(props: {
  groups: Group[];
  connections: Connection[];
  filter: Filter;
  onFilter: (f: Filter) => void;
  onNew: () => void;
  onEdit: (g: Group) => void;
  onDelete: (g: Group) => void;
}) {
  const { t } = useTranslation("connections");
  const { groups, connections, filter, onFilter } = props;
  const item = (active: boolean) =>
    `flex w-full items-center gap-2 rounded-lg px-3 py-2 text-left text-sm ${active ? "bg-primary-subtle font-medium text-primary" : "text-muted hover:bg-primary-subtle hover:text-text"}`;
  const count = (n: number) => <span className="ml-auto text-xs tabular-nums">{n}</span>;
  return (
    <aside className="flex w-60 shrink-0 flex-col border-r border-border bg-surface">
      <h2 className="flex items-center gap-2 px-4 pt-4 pb-2 text-xs font-semibold tracking-wide text-muted uppercase">
        <Layers className="size-3.5" aria-hidden />
        {t("groups.title")}
      </h2>
      <nav className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2" aria-label={t("groups.title")}>
        <button type="button" className={item(filter.kind === "all")} onClick={() => onFilter({ kind: "all" })}>
          {t("groups.all")}
          {count(connections.length)}
        </button>
        <button type="button" className={item(filter.kind === "favorites")} onClick={() => onFilter({ kind: "favorites" })}>
          <Star className="size-3.5" aria-hidden />
          {t("groups.favorites")}
          {count(connections.filter((c) => c.isFavorite).length)}
        </button>
        <div className="my-2 border-t border-border" />
        {groups.map((g) => (
          <div key={g.id} className="group/g relative">
            <button type="button" className={item(filter.kind === "group" && filter.id === g.id)} onClick={() => onFilter({ kind: "group", id: g.id })}>
              <span className="size-2.5 shrink-0 rounded-full" style={{ background: groupColor(g.color) }} aria-hidden />
              <span className="truncate">{g.name}</span>
              {g.isSensitive && <ShieldAlert className="size-3.5 shrink-0 text-danger" aria-label={t("groups.sensitive")} />}
              {count(g.connectionCount)}
            </button>
            <div className="absolute top-1/2 right-8 hidden -translate-y-1/2 gap-0.5 group-focus-within/g:flex group-hover/g:flex">
              <button type="button" className="rounded p-1 text-muted hover:bg-surface hover:text-text" onClick={() => props.onEdit(g)} aria-label={t("groups.edit")} title={t("groups.edit")}>
                <Pencil className="size-3.5" aria-hidden />
              </button>
              <button type="button" className="rounded p-1 text-muted hover:bg-surface hover:text-danger" onClick={() => props.onDelete(g)} aria-label={t("groups.delete")} title={t("groups.delete")}>
                <Trash2 className="size-3.5" aria-hidden />
              </button>
            </div>
          </div>
        ))}
        <button type="button" className={item(filter.kind === "ungrouped")} onClick={() => onFilter({ kind: "ungrouped" })}>
          <span className="size-2.5 shrink-0 rounded-full border border-border" aria-hidden />
          {t("groups.ungrouped")}
          {count(connections.filter((c) => !c.groupId).length)}
        </button>
      </nav>
      <div className="border-t border-border p-2">
        <button type="button" className={item(false)} onClick={props.onNew}>
          <Plus className="size-4" aria-hidden />
          {t("groups.new")}
        </button>
      </div>
    </aside>
  );
}

function DeleteGroupDialog({ group, onClose, onDone }: { group: Group; onClose: () => void; onDone: () => void }) {
  const { t } = useTranslation(["connections", "common"]);
  const refresh = useData((s) => s.refresh);
  const [busy, setBusy] = useState(false);
  return (
    <ConfirmSmall
      title={t("groups.delete")}
      body={t("groups.deleteConfirm", { name: group.name, count: group.connectionCount })}
      confirm={t("connections:actions.delete")}
      busy={busy}
      onCancel={onClose}
      onConfirm={async () => {
        setBusy(true);
        await api.groupDelete(group.id).catch(() => undefined);
        await refresh();
        onDone();
        onClose();
      }}
    />
  );
}


export function ConfirmSmall(p: { title: string; body: string; confirm: string; busy: boolean; onCancel: () => void; onConfirm: () => void }) {
  const { t } = useTranslation();
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && p.onCancel()}
      size="sm"
      tone="danger"
      title={p.title}
      description={p.body}
      footer={
        <>
          <Button variant="primary" autoFocus onClick={p.onCancel}>{t("actions.cancel")}</Button>
          <Button variant="danger" busy={p.busy} onClick={p.onConfirm}>{p.confirm}</Button>
        </>
      }
    >
      <span />
    </Dialog>
  );
}

function DetailPanel(props: {
  connection: Connection | null;
  onEdit: (c: Connection) => void;
  onDelete: (c: Connection) => void;
  onDuplicate: (c: Connection) => void;
  onTest: (c: Connection) => void;
}) {
  const { t, i18n } = useTranslation(["connections", "common"]);
  const errorText = useErrorText();
  const openTerm = useOpenTerminal();
  const c = props.connection;
  const groups = useData((s) => s.groups);
  const connections = useData((s) => s.connections);
  const sessions = useData((s) => s.sessions);
  const [history, setHistory] = useState<SessionRecord[]>([]);
  const live = c ? sessionsFor(sessions, c.id) : [];
  const liveKey = live.map((s) => s.state).join();

  useEffect(() => {
    if (!c) return;
    let alive = true;
    api.connectionHistory(c.id, 15).then((h) => alive && setHistory(h), () => undefined);
    return () => {
      alive = false;
    };
  }, [c, liveKey]);

  if (!c) {
    return (
      <aside className="hidden w-96 shrink-0 items-center justify-center p-6 lg:flex">
        <EmptyState icon={<Server className="size-8" />}>{t("detail.empty")}</EmptyState>
      </aside>
    );
  }
  const g = groups.find((x) => x.id === c.groupId);
  const jump = connections.find((x) => x.id === c.jumpConnectionId);
  const fmt = new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "short" });
  const outcome = (o: string) =>
    i18n.exists(`connections:outcome.${o}`) ? t(`outcome.${o}`) : errorText({ code: o as never, category: "internal", retryable: false, retryAfterMs: null, details: null });

  return (
    <aside className="flex w-96 shrink-0 flex-col overflow-y-auto">
      <div className="border-b border-border p-5" style={{ borderTop: `4px solid ${groupColor(g?.color)}` }}>
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <h2 className="truncate text-lg font-semibold">{c.name}</h2>
            <p className="truncate font-mono text-sm text-muted" data-selectable>{target(c)}</p>
          </div>
          <StateBadge state={connectionState(live)} />
        </div>
        {g?.isSensitive && (
          <p className="mt-3 flex items-center gap-2 rounded-lg bg-danger/10 px-3 py-2 text-sm font-medium text-danger">
            <ShieldAlert className="size-4" aria-hidden />
            {g.name}
          </p>
        )}
        <div className="mt-4 flex flex-wrap gap-2">
          <Button variant="primary" icon={<SquareTerminal className="size-4" aria-hidden />} onClick={() => openTerm(c)}>
            {t("actions.openTerminal")}
          </Button>
          <Button icon={<Plug className="size-4" aria-hidden />} onClick={() => void connect(c)}>
            {live.length ? t("actions.newSession") : t("actions.connect")}
          </Button>
          <Button icon={<FlaskConical className="size-4" aria-hidden />} onClick={() => props.onTest(c)}>{t("actions.test")}</Button>
          <Button icon={<Pencil className="size-4" aria-hidden />} onClick={() => props.onEdit(c)}>{t("actions.edit")}</Button>
          <Button icon={<Copy className="size-4" aria-hidden />} onClick={() => props.onDuplicate(c)}>{t("actions.duplicate")}</Button>
          <Button variant="danger" icon={<Trash2 className="size-4" aria-hidden />} onClick={() => props.onDelete(c)}>{t("actions.delete")}</Button>
        </div>
      </div>

      {live.length > 0 && (
        <section className="border-b border-border p-5">
          <h3 className="mb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("detail.sessions")}</h3>
          <ul className="flex flex-col gap-2">
            {live.map((s) => (
              <li key={s.id} className="flex items-center justify-between gap-2 text-sm">
                <StateBadge state={s.state} />
                <span className="text-xs text-muted">{s.connectedAt ? fmt.format(new Date(s.connectedAt)) : ""}</span>
                <Button
                  variant="ghost"
                  icon={s.state === "disconnected" ? <PlugZap className="size-4" aria-hidden /> : <Unplug className="size-4" aria-hidden />}
                  onClick={() => void api.sessionClose(s.id)}
                >
                  {s.state === "disconnected" ? t("actions.dismiss") : t("actions.disconnect")}
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 border-b border-border p-5 text-sm">
        <dt className="text-muted">{t("detail.auth")}</dt>
        <dd>{c.authMethods.map((m) => t(`auth.${m}`)).join(" → ")}</dd>
        {c.keyPath && (
          <>
            <dt className="text-muted">{t("detail.keyPath")}</dt>
            <dd className="font-mono text-xs break-all" data-selectable>{c.keyPath}</dd>
          </>
        )}
        {(c.hasPassword || c.hasPassphrase) && (
          <>
            <dt />
            <dd className="text-xs text-muted">{[c.hasPassword && t("detail.savedPassword"), c.hasPassphrase && t("detail.savedPassphrase")].filter(Boolean).join(" · ")}</dd>
          </>
        )}
        <dt className="text-muted">{t("detail.group")}</dt>
        <dd>{g?.name ?? t("groups.ungrouped")}</dd>
        {jump && (
          <>
            <dt className="text-muted">{t("detail.jump")}</dt>
            <dd>{jump.name}</dd>
          </>
        )}
        <dt className="text-muted">{t("detail.protocol")}</dt>
        <dd>{c.transferProtocol.toUpperCase()}</dd>
        {c.portKnocking?.enabled && (
          <>
            <dt className="text-muted">{t("detail.knocking")}</dt>
            <dd>{t("detail.knockingOn", { count: c.portKnocking.steps.length })}</dd>
          </>
        )}
        <dt className="text-muted">{t("detail.lastConnected")}</dt>
        <dd>{c.lastConnectedAt ? fmt.format(new Date(c.lastConnectedAt)) : t("detail.never")}</dd>
        {c.importSource && (
          <dd className="col-span-2 text-xs text-muted">{t("detail.imported", { alias: c.importSource.replace(/^ssh_config:/, "") })}</dd>
        )}
        {c.description && <dd className="col-span-2 text-muted">{c.description}</dd>}
      </dl>

      <section className="p-5">
        <h3 className="mb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t("detail.history")}</h3>
        {history.length === 0 ? (
          <p className="text-sm text-muted">{t("detail.historyEmpty")}</p>
        ) : (
          <ul className="flex flex-col gap-2 text-sm">
            {history.map((h) => (
              <li key={h.id} className="flex items-start justify-between gap-3">
                <span className="min-w-0">
                  <span className={h.outcome === "closed" || h.outcome === "connected" || h.outcome === "ok" ? "" : "text-danger"}>{outcome(h.outcome)}</span>
                  <span className="block text-xs text-muted">
                    {t(`purpose.${h.purpose}`)}
                    {h.authMethod ? ` · ${t(`auth.${h.authMethod}`)}` : ""}
                  </span>
                </span>
                <span className="shrink-0 text-xs text-muted">{fmt.format(new Date(h.startedAt))}</span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </aside>
  );
}
