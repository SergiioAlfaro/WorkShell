import { ArrowLeft, ArrowRight, ArrowUp, ChevronDown, ChevronUp, Eye, EyeOff, File, Folder, FolderPlus, Home, Link2, Loader2, Pencil, RefreshCw, Trash2 } from "lucide-react";
import { type DragEvent, type KeyboardEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { FileEntry } from "@/shared/ipc/bindings/FileEntry";
import type { Listing } from "@/shared/ipc/bindings/Listing";
import { toAppError } from "@/shared/ipc/client";
import { formatBytes, formatDate } from "@/shared/format";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { useErrorText } from "@/shared/ui/ErrorMessage";
import { Field } from "@/shared/ui/Field";

export type Side = "local" | "remote";

/** File operations of one side. */
export interface PanelOps {
  list: (path: string) => Promise<Listing>;
  mkdir: (parent: string, name: string) => Promise<string>;
  rename: (path: string, newName: string) => Promise<string>;
}

/** Drag data between panels. */
export const DRAG_TYPE = "application/x-sshm-files";
interface DragData {
  side: Side;
  paths: string[];
}

type SortKey = "name" | "size" | "modified";

interface Props {
  side: Side;
  title: ReactNode;
  ops: PanelOps | null;
  path: string | null;
  home: string | null;
  onPathChange: (path: string) => void;
  showHidden: boolean;
  onToggleHidden: () => void;
  /** Changes when the folder should be read again (e.g. a transfer ended). */
  reloadKey: number;
  /** Selection changed (paths). */
  onSelection: (paths: string[]) => void;
  onDelete: (entries: FileEntry[]) => void;
  /** Items dropped from the other panel, onto this folder (or a subfolder). */
  onDrop: (paths: string[], destination: string) => void;
  /** Lost connection and similar: shown instead of the list. */
  onListError?: (e: AppError) => void;
  children?: ReactNode;
}

const isDir = (e: FileEntry) => e.kind === "dir" || (e.kind === "symlink" && e.targetKind === "dir");

export function FilePanel(p: Props) {
  const { t, i18n } = useTranslation(["transfer", "common"]);
  const errorText = useErrorText();
  const [listing, setListing] = useState<Listing | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [anchor, setAnchor] = useState<string | null>(null);
  const [sort, setSort] = useState<{ key: SortKey; asc: boolean }>({ key: "name", asc: true });
  const [back, setBack] = useState<string[]>([]);
  const [forward, setForward] = useState<string[]>([]);
  const [editPath, setEditPath] = useState<string | null>(null);
  const [dialog, setDialog] = useState<{ kind: "mkdir" } | { kind: "rename"; entry: FileEntry } | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const shownPath = useRef<string | null>(null);
  const { ops, path, onPathChange, onListError, onSelection } = p;

  // Bumped by refresh and after changes made from this panel.
  const [refresh, setRefresh] = useState(0);
  const [loadedFor, setLoadedFor] = useState<string | null>(null);
  const requestKey = `${path}#${p.reloadKey}#${refresh}`;
  const loading = path !== null && loadedFor !== requestKey;

  useEffect(() => {
    if (!path || !ops) return;
    let alive = true;
    ops.list(path).then(
      (l) => {
        if (!alive) return;
        // A new folder starts with nothing selected.
        if (shownPath.current !== l.path) {
          shownPath.current = l.path;
          setSelected(new Set());
          setAnchor(null);
        }
        setListing(l);
        setError(null);
        setLoadedFor(requestKey);
        if (l.path !== path) onPathChange(l.path);
      },
      (e) => {
        if (!alive) return;
        const err = toAppError(e);
        setError(err);
        setLoadedFor(requestKey);
        onListError?.(err);
      },
    );
    return () => {
      alive = false;
    };
  }, [path, ops, requestKey, onPathChange, onListError]);
  const reloadNow = () => setRefresh((n) => n + 1);


  useEffect(() => onSelection([...selected]), [selected, onSelection]);

  const entries = useMemo(() => {
    const list = (listing?.entries ?? []).filter((e) => p.showHidden || !e.hidden);
    const collator = new Intl.Collator(i18n.language, { numeric: true, sensitivity: "base" });
    const dir = sort.asc ? 1 : -1;
    return list.sort((a, b) => {
      // Folders first, whatever the order.
      const d = Number(isDir(b)) - Number(isDir(a));
      if (d) return d;
      if (sort.key === "size") return (a.size - b.size) * dir || collator.compare(a.name, b.name);
      if (sort.key === "modified") return ((a.modified ?? 0) - (b.modified ?? 0)) * dir || collator.compare(a.name, b.name);
      return collator.compare(a.name, b.name) * dir;
    });
  }, [listing, p.showHidden, sort, i18n.language]);

  const go = (target: string) => {
    if (!path || target === path) return;
    setBack((b) => [...b, path]);
    setForward([]);
    onPathChange(target);
  };
  const goBack = () => {
    const prev = back[back.length - 1];
    if (!prev || !path) return;
    setBack((b) => b.slice(0, -1));
    setForward((f) => [path, ...f]);
    onPathChange(prev);
  };
  const goForward = () => {
    const next = forward[0];
    if (!next || !path) return;
    setForward((f) => f.slice(1));
    setBack((b) => [...b, path]);
    onPathChange(next);
  };
  const parentOf = (x: string) => (x === "/" ? "/" : x.replace(/\/[^/]*\/?$/, "") || "/");
  const open = (e: FileEntry) => {
    if (isDir(e) && !e.nameLossy) go(e.path);
  };

  const click = (e: FileEntry, ev: { ctrlKey: boolean; shiftKey: boolean; metaKey: boolean }) => {
    if (ev.shiftKey && anchor) {
      const a = entries.findIndex((x) => x.path === anchor);
      const b = entries.findIndex((x) => x.path === e.path);
      const [from, to] = a < b ? [a, b] : [b, a];
      setSelected(new Set(entries.slice(from, to + 1).map((x) => x.path)));
    } else if (ev.ctrlKey || ev.metaKey) {
      setSelected((s) => {
        const n = new Set(s);
        if (n.has(e.path)) n.delete(e.path);
        else n.add(e.path);
        return n;
      });
      setAnchor(e.path);
    } else {
      setSelected(new Set([e.path]));
      setAnchor(e.path);
    }
  };

  const selEntries = entries.filter((e) => selected.has(e.path));
  const usable = selEntries.filter((e) => !e.nameLossy);

  const onKey = (ev: KeyboardEvent) => {
    if (dialog || editPath !== null) return;
    const idx = entries.findIndex((x) => x.path === anchor);
    const move = (d: number) => {
      const next = entries[Math.max(0, Math.min(entries.length - 1, (idx < 0 ? -1 : idx) + d))];
      if (!next) return;
      ev.preventDefault();
      click(next, { ctrlKey: false, metaKey: false, shiftKey: ev.shiftKey });
      if (!ev.shiftKey) setAnchor(next.path);
      listRef.current?.querySelector(`[data-path="${CSS.escape(next.path)}"]`)?.scrollIntoView({ block: "nearest" });
    };
    if (ev.key === "ArrowDown") move(1);
    else if (ev.key === "ArrowUp") move(-1);
    else if (ev.key === "Enter" && selEntries.length === 1) open(selEntries[0]!);
    else if (ev.key === "Backspace" || (ev.altKey && ev.key === "ArrowUp")) {
      ev.preventDefault();
      if (path) go(parentOf(path));
    } else if (ev.key === "F5") {
      ev.preventDefault();
      reloadNow();
    } else if (ev.key === "F2" && usable.length === 1) {
      ev.preventDefault();
      setDialog({ kind: "rename", entry: usable[0]! });
    } else if (ev.key === "F7") {
      ev.preventDefault();
      setDialog({ kind: "mkdir" });
    } else if (ev.key === "Delete" && usable.length) {
      ev.preventDefault();
      p.onDelete(usable);
    } else if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "a") {
      ev.preventDefault();
      setSelected(new Set(entries.map((x) => x.path)));
    }
  };

  const drag = (ev: DragEvent, e: FileEntry) => {
    const paths = selected.has(e.path) ? usable.map((x) => x.path) : [e.path];
    if (!paths.length || e.nameLossy) return ev.preventDefault();
    const data: DragData = { side: p.side, paths };
    ev.dataTransfer.setData(DRAG_TYPE, JSON.stringify(data));
    ev.dataTransfer.effectAllowed = "copy";
  };
  const accepts = (ev: DragEvent) => ev.dataTransfer.types.includes(DRAG_TYPE);
  const drop = (ev: DragEvent, destination: string) => {
    if (!accepts(ev)) return;
    ev.preventDefault();
    ev.stopPropagation();
    setDropTarget(null);
    try {
      const data = JSON.parse(ev.dataTransfer.getData(DRAG_TYPE)) as DragData;
      if (data.side !== p.side && data.paths.length) p.onDrop(data.paths, destination);
    } catch {
      /* not ours */
    }
  };

  const openMkdir = () => setDialog({ kind: "mkdir" });
  const openRename = () => usable[0] && setDialog({ kind: "rename", entry: usable[0] });
  const columns: { key: SortKey; align: string }[] = [
    { key: "name", align: "" },
    { key: "size", align: "justify-end" },
    { key: "modified", align: "" },
  ];
  const sortHeader = (key: SortKey, label: string, align = "") => (
    <button
      type="button"
      className={`flex items-center gap-1 hover:text-text ${align}`}
      onClick={() => setSort((s) => ({ key, asc: s.key === key ? !s.asc : true }))}
    >
      {label}
      {sort.key === key && <span className="sr-only">{t(sort.asc ? "columns.sortedAsc" : "columns.sortedDesc")}</span>}
      {sort.key === key && (sort.asc ? <ChevronUp className="size-3" aria-hidden /> : <ChevronDown className="size-3" aria-hidden />)}
    </button>
  );
  const tool = (label: string, icon: ReactNode, onClick: () => void, disabled = false) => (
    <button
      type="button"
      className="rounded-md p-1.5 text-muted hover:bg-primary-subtle hover:text-text disabled:opacity-40 disabled:hover:bg-transparent"
      aria-label={label}
      title={label}
      disabled={disabled || !ops}
      onClick={onClick}
    >
      {icon}
    </button>
  );

  return (
    <section
      className={`flex min-h-0 min-w-0 flex-1 flex-col rounded-xl border bg-surface ${dropTarget === "" ? "border-primary ring-2 ring-primary/40" : "border-border"}`}
      aria-label={typeof p.title === "string" ? p.title : t(p.side)}
      data-panel={p.side}
      onDragOver={(ev) => {
        if (accepts(ev) && path) {
          ev.preventDefault();
          if (dropTarget === null) setDropTarget("");
        }
      }}
      onDragLeave={(ev) => {
        if (!ev.currentTarget.contains(ev.relatedTarget as Node)) setDropTarget(null);
      }}
      onDrop={(ev) => path && drop(ev, path)}
    >
      <header className="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">{p.title}</header>
      {p.children}
      {ops && path && (
        <>
          <div className="flex shrink-0 items-center gap-0.5 border-b border-border px-2 py-1">
            {tool(t("panel.back"), <ArrowLeft className="size-4" aria-hidden />, goBack, !back.length)}
            {tool(t("panel.forward"), <ArrowRight className="size-4" aria-hidden />, goForward, !forward.length)}
            {tool(t("panel.up"), <ArrowUp className="size-4" aria-hidden />, () => go(parentOf(path)), path === "/")}
            {tool(t("panel.home"), <Home className="size-4" aria-hidden />, () => p.home && go(p.home))}
            {editPath !== null ? (
              <input
                autoFocus
                aria-label={t("panel.path")}
                className="mx-1 h-8 min-w-0 flex-1 rounded-md border border-primary bg-surface px-2 font-mono text-sm"
                value={editPath}
                onChange={(e) => setEditPath(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    const v = editPath.trim();
                    setEditPath(null);
                    if (v.startsWith("/")) go(v);
                  } else if (e.key === "Escape") setEditPath(null);
                }}
                onBlur={() => setEditPath(null)}
              />
            ) : (
              <button
                type="button"
                className="mx-1 h-8 min-w-0 flex-1 truncate rounded-md px-2 text-left font-mono text-sm hover:bg-primary-subtle"
                title={path}
                aria-label={`${t("panel.path")}: ${path}`}
                onClick={() => setEditPath(path)}
                data-path-bar
              >
                {path}
              </button>
            )}
            {tool(t("panel.refresh"), loading ? <Loader2 className="size-4 animate-spin" aria-hidden /> : <RefreshCw className="size-4" aria-hidden />, reloadNow)}
            {tool(t("panel.newFolder"), <FolderPlus className="size-4" aria-hidden />, openMkdir)}
            {tool(t("panel.rename"), <Pencil className="size-4" aria-hidden />, openRename, usable.length !== 1)}
            {tool(t("panel.delete"), <Trash2 className="size-4" aria-hidden />, () => p.onDelete(usable), !usable.length)}
            {tool(t("panel.showHidden"), p.showHidden ? <Eye className="size-4" aria-hidden /> : <EyeOff className="size-4" aria-hidden />, p.onToggleHidden)}
          </div>
          <div className="grid shrink-0 grid-cols-[1fr_6rem_9rem] gap-2 border-b border-border px-3 py-1.5 text-xs font-medium text-muted">
            {columns.map((c) => (
              <span key={c.key} className={`flex ${c.align}`}>
                {sortHeader(c.key, t(`columns.${c.key}`))}
              </span>
            ))}
          </div>
          <div
            ref={listRef}
            // A listbox needs options; while the folder is empty or failed it is a plain group.
            role={entries.length && !error ? "listbox" : "group"}
            aria-multiselectable={entries.length && !error ? true : undefined}
            aria-label={t("panel.path")}
            tabIndex={0}
            onKeyDown={onKey}
            className="min-h-0 flex-1 overflow-y-auto focus:outline-none focus-visible:ring-2 focus-visible:ring-primary/50"
            data-file-list={p.side}
            onClick={(e) => e.target === e.currentTarget && setSelected(new Set())}
          >
            {error ? (
              <p className="p-4 text-sm text-danger" role="alert">{errorText(error)}</p>
            ) : entries.length === 0 && !loading ? (
              <p className="p-4 text-sm text-muted">{t("panel.empty")}</p>
            ) : (
              entries.map((e) => {
                const sel = selected.has(e.path);
                const Icon = e.kind === "symlink" ? Link2 : isDir(e) ? Folder : File;
                return (
                  <div
                    key={e.path}
                    role="option"
                    aria-selected={sel}
                    data-path={e.path}
                    data-name={e.name}
                    draggable={!e.nameLossy}
                    onDragStart={(ev) => drag(ev, e)}
                    onDragOver={(ev) => {
                      if (isDir(e) && accepts(ev)) {
                        ev.preventDefault();
                        ev.stopPropagation();
                        setDropTarget(e.path);
                      }
                    }}
                    onDrop={(ev) => isDir(e) && drop(ev, e.path)}
                    onClick={(ev) => click(e, ev)}
                    onDoubleClick={() => open(e)}
                    title={e.nameLossy ? t("panel.lossyName") : e.name}
                    className={`grid cursor-default grid-cols-[1fr_6rem_9rem] items-center gap-2 px-3 py-1 text-sm ${
                      sel ? "bg-primary-subtle" : "hover:bg-primary-subtle/50"
                    } ${dropTarget === e.path ? "ring-2 ring-primary ring-inset" : ""} ${e.hidden ? "opacity-70" : ""}`}
                  >
                    <span className="flex min-w-0 items-center gap-2">
                      <Icon className={`size-4 shrink-0 ${isDir(e) ? "text-primary" : "text-muted"}`} aria-hidden />
                      <span className={`truncate ${e.nameLossy ? "italic text-muted" : ""}`} data-selectable>{e.name}</span>
                    </span>
                    <span className="text-right text-xs text-muted tabular-nums">{e.kind === "file" ? formatBytes(e.size, i18n.language) : ""}</span>
                    <span className="truncate text-xs text-muted">{formatDate(e.modified, i18n.language)}</span>
                  </div>
                );
              })
            )}
          </div>
          <footer className="flex h-7 shrink-0 items-center gap-3 border-t border-border px-3 text-xs text-muted">
            <span>{t("panel.items", { count: entries.length })}</span>
            {selected.size > 0 && <span>{t("panel.selected", { count: selected.size })}</span>}
          </footer>
        </>
      )}
      {dialog && ops && path && (
        <NameDialog
          title={dialog.kind === "mkdir" ? t("dialogs.newFolder") : t("dialogs.rename")}
          label={dialog.kind === "mkdir" ? t("dialogs.folderName") : t("dialogs.newName")}
          confirm={dialog.kind === "mkdir" ? t("dialogs.create") : t("dialogs.save")}
          initial={dialog.kind === "rename" ? dialog.entry.name : ""}
          onCancel={() => setDialog(null)}
          onSubmit={async (name) => {
            if (dialog.kind === "mkdir") await ops.mkdir(path, name);
            else await ops.rename(dialog.entry.path, name);
            setDialog(null);
            reloadNow();
            listRef.current?.focus();
          }}
        />
      )}
    </section>
  );
}

function NameDialog(p: { title: string; label: string; confirm: string; initial: string; onCancel: () => void; onSubmit: (name: string) => Promise<void> }) {
  const { t } = useTranslation("common");
  const errorText = useErrorText();
  const [name, setName] = useState(p.initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async () => {
    setBusy(true);
    try {
      await p.onSubmit(name.trim());
    } catch (e) {
      setError(errorText(toAppError(e)) ?? null);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      size="sm"
      onOpenChange={(o) => !o && p.onCancel()}
      title={p.title}
      footer={
        <>
          <Button onClick={p.onCancel}>{t("actions.cancel")}</Button>
          <Button variant="primary" busy={busy} disabled={!name.trim()} onClick={() => void submit()}>
            {p.confirm}
          </Button>
        </>
      }
    >
      <Field
        label={p.label}
        value={name}
        data-autofocus=""
        maxLength={255}
        error={error}
        onChange={(e) => {
          setName(e.target.value);
          setError(null);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" && name.trim()) void submit();
        }}
      />
    </Dialog>
  );
}
