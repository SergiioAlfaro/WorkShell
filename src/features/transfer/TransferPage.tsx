import { ArrowLeftToLine, ArrowRightToLine, HardDrive, Loader2, PlugZap, Server, ShieldAlert, X } from "lucide-react";
import { useCallback, useEffect, useEffectEvent, useMemo, useState } from "react";
import { useSearchParams } from "react-router";
import { useTranslation } from "react-i18next";

import { useData } from "@/app/dataStore";
import { ensureSession } from "@/features/sessions/ensureSession";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { FileEntry } from "@/shared/ipc/bindings/FileEntry";
import { api, toAppError } from "@/shared/ipc/client";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { useErrorText } from "@/shared/ui/ErrorMessage";
import { groupColor } from "@/shared/ui/groupColors";
import { toast } from "@/shared/ui/toast";

import { FilePanel, type PanelOps } from "./FilePanel";
import { EMPTY_REMOTE, usePanels } from "./panelStore";
import { TransferQueue } from "./TransferQueue";

const LIST_PREVIEW = 8;

/** File Transfer: local panel, remote panel and the queue (UI_UX §3.7). */
export function TransferPage() {
  const { t } = useTranslation(["transfer", "common"]);
  const errorText = useErrorText();
  const { localPath, localHome, remote, showHidden, reload, setLocal, setRemote, toggleHidden } = usePanels();
  const connections = useData((s) => s.connections);
  const groups = useData((s) => s.groups);
  const session = useData((s) => (remote.sessionId ? s.sessions[remote.sessionId] : undefined));
  const [localSel, setLocalSel] = useState<string[]>([]);
  const [remoteSel, setRemoteSel] = useState<string[]>([]);
  const [deleting, setDeleting] = useState<{ side: "local" | "remote"; entries: FileEntry[] } | null>(null);

  // Opened from a terminal ("Files of this server"): choose that server.
  const [params, setParams] = useSearchParams();
  const wanted = params.get("connection");

  const conn = connections.find((c) => c.id === remote.connectionId);
  const group = groups.find((g) => g.id === conn?.groupId);
  const serverName = conn?.name ?? remote.label;

  useEffect(() => {
    if (localPath === null) {
      api.localHome().then((h) => setLocal(h, h), () => setLocal("/", "/"));
    }
  }, [localPath, setLocal]);

  // The connection dropped under the panel.
  useEffect(() => {
    if (remote.status === "ready" && remote.sessionId && (!session || session.state !== "connected")) {
      setRemote({ status: "lost" });
    }
  }, [session, remote.status, remote.sessionId, setRemote]);

  const localOps: PanelOps = useMemo(() => ({ list: api.localList, mkdir: api.localMkdir, rename: api.localRename }), []);
  const remoteOps: PanelOps | null = useMemo(() => {
    const sid = remote.sessionId;
    if (!sid || remote.status !== "ready" || remote.protocol !== "sftp") return null;
    return {
      list: (p) => api.remoteList(sid, p),
      mkdir: (parent, name) => api.remoteMkdir(sid, parent, name),
      rename: (p, n) => api.remoteRename(sid, p, n),
    };
  }, [remote.sessionId, remote.status, remote.protocol]);

  const choose = async (connectionId: string) => {
    const previous = usePanels.getState().remote.sessionId;
    if (previous) void api.remoteClose(previous).catch(() => undefined);
    setRemote({ ...EMPTY_REMOTE, connectionId, status: "connecting" });
    try {
      const { sessionId, adopt } = await ensureSession(connectionId);
      const opened = await api.remoteOpen(sessionId, adopt);
      // The user may have picked another server meanwhile.
      if (usePanels.getState().remote.connectionId !== connectionId) {
        void api.remoteClose(sessionId).catch(() => undefined);
        return;
      }
      setRemote({ sessionId, label: opened.label, home: opened.home, path: opened.home, protocol: opened.protocol, status: "ready", error: null });
    } catch (e) {
      if (usePanels.getState().remote.connectionId === connectionId) setRemote({ status: "error", error: toAppError(e) });
    }
  };
  const openWanted = useEffectEvent((id: string) => {
    if (usePanels.getState().remote.connectionId !== id) void choose(id);
  });
  useEffect(() => {
    if (!wanted) return;
    setParams({}, { replace: true });
    openWanted(wanted);
  }, [wanted, setParams]);
  const closeRemote = () => {
    if (remote.sessionId) void api.remoteClose(remote.sessionId).catch(() => undefined);
    setRemote(EMPTY_REMOTE);
  };

  const start = async (direction: "upload" | "download", sources: string[], destination: string | null) => {
    if (!remote.sessionId || !destination || !sources.length) return;
    try {
      await api.transferStart(remote.sessionId, direction, sources, destination);
    } catch (e) {
      toast({ tone: "error", title: t(`actions.${direction}`), body: errorText(toAppError(e)) ?? undefined });
    }
  };
  const upload = () => void start("upload", localSel, remote.path);
  const download = () => void start("download", remoteSel, localPath);
  const scpMode = remote.status === "ready" && remote.protocol === "scp";
  const [scpPaths, setScpPaths] = useState("");
  // SCP-only: typed paths, one transfer per source folder.
  const scpSources = scpPaths
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.startsWith("/") && l.length > 1);
  const downloadTyped = () => {
    const byParent = new Map<string, string[]>();
    for (const p of scpSources) {
      const clean = p.replace(/\/+$/, "");
      const parent = clean.slice(0, clean.lastIndexOf("/")) || "/";
      byParent.set(parent, [...(byParent.get(parent) ?? []), clean]);
    }
    for (const group of byParent.values()) void start("download", group, localPath);
    setScpPaths("");
  };

  const onListError = useCallback(
    (e: AppError) => {
      if (e.code === "SSH_CONNECTION_LOST" || e.code === "SESSION_NOT_FOUND") setRemote({ status: "lost" });
    },
    [setRemote],
  );
  const setRemotePath = useCallback((path: string) => setRemote({ path }), [setRemote]);
  const setLocalPath = useCallback((path: string) => setLocal(path), [setLocal]);

  const remoteTitle = (
    <div className="flex min-w-0 flex-1 items-center gap-2">
      <Server className="size-4 shrink-0 text-muted" aria-hidden />
      {/* Below 1280 px the word gives its room to the server name (long in fr, eu). */}
      <span className="sr-only text-xs font-semibold tracking-wide text-muted uppercase xl:not-sr-only">{t("remote")}</span>
      <select
        aria-label={t("server.choose")}
        className="h-8 min-w-0 flex-1 rounded-md border border-control bg-surface px-2 text-sm"
        value={remote.connectionId ?? ""}
        onChange={(e) => e.target.value && void choose(e.target.value)}
        data-server-select
        style={{ borderLeft: `4px solid ${groupColor(group?.color)}` }}
      >
        <option value="">{t("server.placeholder")}</option>
        {connections.map((c) => (
          <option key={c.id} value={c.id}>
            {c.name} ({c.username}@{c.host})
          </option>
        ))}
      </select>
      {group?.isSensitive && (
        <span className="flex shrink-0 items-center gap-1 rounded bg-danger/15 px-2 py-0.5 text-xs font-semibold text-danger uppercase" title={group.name}>
          <ShieldAlert className="size-3.5" aria-hidden />
          {group.name}
        </span>
      )}
      {remote.status === "ready" && <span className="size-2 shrink-0 rounded-full bg-success" aria-label={t("terminal:status.running")} />}
      {remote.connectionId && (
        <button type="button" className="rounded-md p-1 text-muted hover:bg-primary-subtle hover:text-text" aria-label={t("server.disconnect")} title={t("server.disconnect")} onClick={closeRemote}>
          <X className="size-4" aria-hidden />
        </button>
      )}
    </div>
  );

  const remoteNotice =
    remote.status === "ready" ? null : (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center text-sm text-muted" data-remote-status={remote.status}>
        {remote.status === "idle" && <p>{t("server.noServer")}</p>}
        {remote.status === "connecting" && (
          <p className="flex items-center gap-2">
            <Loader2 className="size-4 animate-spin" aria-hidden />
            {t("server.connecting")}
          </p>
        )}
        {remote.status === "error" && (
          <p className="max-w-sm text-danger" role="alert">
            {remote.error?.code === "SFTP_UNAVAILABLE" ? t("server.sftpUnavailable") : errorText(remote.error)}
          </p>
        )}
        {remote.status === "lost" && (
          <>
            <p className="text-danger" role="alert">{t("server.lost")}</p>
            {remote.connectionId && (
              <Button variant="primary" icon={<PlugZap className="size-4" aria-hidden />} onClick={() => remote.connectionId && void choose(remote.connectionId)}>
                {t("server.reconnect")}
              </Button>
            )}
          </>
        )}
      </div>
    );

  const ready = remote.status === "ready";
  const scpPanel = scpMode && (
    <div className="flex flex-1 flex-col gap-4 overflow-y-auto p-4 text-sm" data-scp-mode>
      <div className="rounded-lg border border-warning/40 bg-warning/10 p-3">
        <p className="font-semibold">{t("server.scpMode")}</p>
        <p className="mt-1 text-muted">{t("server.scpModeBody")}</p>
      </div>
      <label className="flex flex-col gap-1.5 font-medium">
        {t("server.destination")}
        <input
          className="h-10 rounded-lg border border-control bg-surface px-3 font-mono text-sm font-normal"
          value={remote.path ?? ""}
          onChange={(e) => setRemote({ path: e.target.value })}
          data-scp-destination
        />
      </label>
      <label className="flex flex-col gap-1.5 font-medium">
        {t("server.downloadPaths")}
        <textarea
          className="min-h-28 rounded-lg border border-control bg-surface p-3 font-mono text-sm font-normal"
          value={scpPaths}
          onChange={(e) => setScpPaths(e.target.value)}
          placeholder={t("server.downloadPathsHint")}
          data-scp-paths
        />
      </label>
    </div>
  );
  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      <div className="flex min-h-0 flex-1 gap-2">
        <FilePanel
          side="local"
          title={
            <span className="flex items-center gap-2 text-xs font-semibold tracking-wide text-muted uppercase">
              <HardDrive className="size-4" aria-hidden />
              {t("local")}
            </span>
          }
          ops={localOps}
          path={localPath}
          home={localHome}
          onPathChange={setLocalPath}
          showHidden={showHidden}
          onToggleHidden={toggleHidden}
          reloadKey={reload.local}
          onSelection={setLocalSel}
          onDelete={(entries) => setDeleting({ side: "local", entries })}
          onDrop={(paths, dest) => void start("download", paths, dest)}
        />
        <div className="flex shrink-0 flex-col items-center justify-center gap-2">
          <Button
            variant="primary"
            className="h-auto w-24 flex-col px-3 py-2"
            disabled={!ready || !localSel.length || !remote.path?.startsWith("/")}
            onClick={upload}
            title={ready ? t("actions.uploadTo", { server: serverName }) : undefined}
            aria-label={ready ? t("actions.uploadTo", { server: serverName }) : t("actions.upload")}
          >
            <ArrowRightToLine className="size-4" aria-hidden />
            <span className="text-xs">{t("actions.upload")}</span>
          </Button>
          <Button
            variant="primary"
            className="h-auto w-24 flex-col px-3 py-2"
            disabled={!ready || (scpMode ? !scpSources.length : !remoteSel.length)}
            onClick={scpMode ? downloadTyped : download}
            title={ready ? t("actions.downloadFrom", { server: serverName }) : undefined}
            aria-label={ready ? t("actions.downloadFrom", { server: serverName }) : t("actions.download")}
          >
            <ArrowLeftToLine className="size-4" aria-hidden />
            <span className="text-xs">{t("actions.download")}</span>
          </Button>
        </div>
        <FilePanel
          side="remote"
          title={remoteTitle}
          ops={remoteOps}
          path={ready && !scpMode ? remote.path : null}
          home={remote.home}
          onPathChange={setRemotePath}
          showHidden={showHidden}
          onToggleHidden={toggleHidden}
          reloadKey={reload.remote}
          onSelection={setRemoteSel}
          onDelete={(entries) => setDeleting({ side: "remote", entries })}
          onDrop={(paths, dest) => void start("upload", paths, dest)}
          onListError={onListError}
        >
          {remoteNotice}
          {scpPanel}
        </FilePanel>
      </div>
      <TransferQueue />
      {deleting && (
        <DeleteFilesDialog
          side={deleting.side}
          entries={deleting.entries}
          serverName={serverName}
          sensitive={!!group?.isSensitive}
          sessionId={remote.sessionId}
          onClose={(changed) => {
            setDeleting(null);
            if (changed) usePanels.getState().bump(deleting.side);
          }}
        />
      )}
    </div>
  );
}

function DeleteFilesDialog(p: {
  side: "local" | "remote";
  entries: FileEntry[];
  serverName: string;
  sensitive: boolean;
  sessionId: string | null;
  onClose: (changed: boolean) => void;
}) {
  const { t } = useTranslation(["transfer", "common"]);
  const errorText = useErrorText();
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [permanent, setPermanent] = useState(false);
  const paths = p.entries.map((e) => e.path);
  const needsName = p.side === "remote" && p.sensitive;
  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      if (p.side === "local") await api.localDelete(paths, permanent);
      else if (p.sessionId) await api.remoteDelete(p.sessionId, paths, needsName ? typed : null);
      p.onClose(true);
    } catch (e) {
      const err = toAppError(e);
      if (err.code === "FS_TRASH_UNAVAILABLE") setPermanent(true);
      else setError(err);
    } finally {
      setBusy(false);
    }
  };
  const title =
    p.side === "remote" ? t("dialogs.deleteRemote", { server: p.serverName }) : permanent ? t("dialogs.trashUnavailable") : t("dialogs.deleteLocal");
  const body =
    p.side === "remote"
      ? t("dialogs.deleteRemoteBody", { count: paths.length })
      : permanent
        ? t("dialogs.trashUnavailableBody")
        : t("dialogs.deleteLocalBody", { count: paths.length });
  return (
    <Dialog
      open
      size="md"
      tone="danger"
      onOpenChange={(o) => !o && p.onClose(false)}
      title={title}
      description={body}
      footer={
        <>
          <Button autoFocus onClick={() => p.onClose(false)}>{t("common:actions.cancel")}</Button>
          <Button variant="danger" busy={busy} disabled={needsName && typed !== p.serverName} onClick={() => void run()}>
            {p.side === "remote" ? t("dialogs.delete") : permanent ? t("dialogs.deletePermanently") : t("dialogs.moveToTrash")}
          </Button>
        </>
      }
    >
      <ul className="max-h-48 overflow-y-auto rounded-lg border border-border bg-bg p-2 font-mono text-xs" data-delete-list>
        {p.entries.slice(0, LIST_PREVIEW).map((e) => (
          <li key={e.path} className="truncate" data-selectable>{e.path}</li>
        ))}
        {p.entries.length > LIST_PREVIEW && <li className="text-muted">{t("dialogs.andMore", { count: p.entries.length - LIST_PREVIEW })}</li>}
      </ul>
      {needsName && (
        <label className="mt-4 flex flex-col gap-1.5 text-sm">
          {t("dialogs.typeName", { name: p.serverName })}
          <input
            className="h-10 rounded-lg border border-control bg-surface px-3"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            data-confirm-name
          />
        </label>
      )}
      {error && <p className="mt-3 text-sm text-danger" role="alert">{errorText(error)}</p>}
    </Dialog>
  );
}
