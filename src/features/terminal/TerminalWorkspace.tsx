import { ChevronDown, ChevronUp, Plus, RotateCw, Search, ShieldAlert, SquareTerminal, X } from "lucide-react";
import { Suspense, lazy, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";

import { useData } from "@/app/dataStore";
import { Button } from "@/shared/ui/Button";
import { Dialog } from "@/shared/ui/Dialog";
import { useErrorText } from "@/shared/ui/ErrorMessage";
import { groupColor } from "@/shared/ui/groupColors";
import { api } from "@/shared/ipc/client";
import { toast } from "@/shared/ui/toast";

import { handles } from "./termHandles";
import { type Tab, type TabStatus, closeTab, openTerminal, reconnectTab, useTerminals } from "./terminalStore";
import { useTermUi } from "./termUi";
import { terminalTheme } from "./xtermTheme";
import { useSettings } from "@/app/settingsStore";
import { useAppStore } from "@/app/store";

// xterm.js is loaded with the first terminal, not at start-up (RNF-12).
const TerminalView = lazy(() => import("./TerminalView").then((m) => ({ default: m.TerminalView })));

const STATUS_DOT: Record<TabStatus, string> = {
  connecting: "bg-warning animate-pulse",
  running: "bg-success",
  exited: "bg-border",
  disconnected: "bg-danger",
  failed: "bg-danger",
};

/**
 * Terminal tabs. Mounted for as long as the app is unlocked (hidden on other
 * pages) so shells and screens survive navigation.
 */
export function TerminalWorkspace({ visible }: { visible: boolean }) {
  // A terminal theme chosen apart from the app theme also sets the
  // background around the text area.
  const termPref = useSettings((s) => s.settings?.terminalTheme);
  useAppStore((s) => s.prefs.theme); // re-render on theme changes
  const termBg = {
    "--c-term-bg": terminalTheme(termPref).background,
  } as React.CSSProperties;
  const { t } = useTranslation("terminal");
  const navigate = useNavigate();
  const tabs = useTerminals((s) => s.tabs);
  const activeKey = useTerminals((s) => s.activeKey);
  const active = tabs.find((x) => x.key === activeKey) ?? null;

  // Shortcuts that work while on the terminal page (UI_UX §5).
  useEffect(() => {
    if (!visible) return;
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      const st = useTerminals.getState();
      const i = st.tabs.findIndex((x) => x.key === st.activeKey);
      const go = (d: number) => {
        if (!st.tabs.length) return;
        e.preventDefault();
        st.setActive(st.tabs[(i + d + st.tabs.length) % st.tabs.length]!.key);
      };
      const k = e.key.toLowerCase();
      if (e.key === "Tab") go(e.shiftKey ? -1 : 1);
      else if (e.key === "PageDown") go(1);
      else if (e.key === "PageUp") go(-1);
      else if (e.shiftKey && k === "w" && st.activeKey) {
        e.preventDefault();
        void closeTab(st.activeKey);
      } else if (e.shiftKey && k === "t") {
        e.preventDefault();
        const cur = st.tabs[i];
        if (cur) void openTerminal(cur.connectionId);
      } else if (e.shiftKey && k === "f" && st.activeKey) {
        e.preventDefault();
        useTermUi.getState().setSearchOpen(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [visible]);

  return (
    <section className={`flex min-h-0 flex-1 flex-col ${visible ? "" : "hidden"}`} aria-label={t("tabs.label")} data-terminal-workspace>
      {tabs.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
          <SquareTerminal className="size-10 text-muted" aria-hidden />
          <h2 className="text-lg font-semibold">{t("empty.title")}</h2>
          <p className="max-w-sm text-sm text-muted">{t("empty.body")}</p>
          <Button variant="primary" onClick={() => void navigate("/connections")}>
            {t("empty.goConnections")}
          </Button>
        </div>
      ) : (
        <>
          <TabBar tabs={tabs} activeKey={activeKey} />
          {active && <TerminalHeader tab={active} />}
          <div className="relative min-h-0 flex-1 bg-[var(--c-term-bg)]" style={termBg}>
            <Suspense fallback={null}>
              {tabs.map((tab) => (
                <TerminalView key={tab.key} tab={tab} active={visible && tab.key === activeKey} />
              ))}
            </Suspense>
            {active && <SearchBar tabKey={active.key} />}
          </div>
          {active && active.status !== "running" && <EndedBar tab={active} />}
        </>
      )}
      <ContextMenu />
      <PasteDialog />
      <LinkDialog />
    </section>
  );
}

function TabBar({ tabs, activeKey }: { tabs: Tab[]; activeKey: string | null }) {
  const { t } = useTranslation("terminal");
  const connections = useData((s) => s.connections);
  const groups = useData((s) => s.groups);
  const setActive = useTerminals((s) => s.setActive);
  const move = useTerminals((s) => s.move);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [drag, setDrag] = useState<string | null>(null);
  const active = tabs.find((x) => x.key === activeKey);
  // With many tabs the bar scrolls: keep the active one in view.
  useEffect(() => {
    if (activeKey) document.querySelector(`[data-tab-key="${CSS.escape(activeKey)}"]`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [activeKey, tabs.length]);

  return (
    <div className="flex h-10 shrink-0 items-stretch gap-1 border-b border-border bg-surface px-2">
      {/* Only the tabs are in the tablist; the actions beside them are not tabs. */}
      <div className="flex min-w-0 items-stretch gap-1 overflow-x-auto" role="tablist" aria-label={t("tabs.label")}>
        {tabs.map((tab, i) => {
          const conn = connections.find((c) => c.id === tab.connectionId);
          const group = groups.find((g) => g.id === conn?.groupId);
          const name = tab.title ?? conn?.name ?? tab.label;
          const selected = tab.key === activeKey;
          return (
            <div
              key={tab.key}
              role="tab"
              aria-selected={selected}
              tabIndex={selected ? 0 : -1}
              draggable={renaming !== tab.key}
              onDragStart={() => setDrag(tab.key)}
              onDragOver={(e) => e.preventDefault()}
              onDrop={() => {
                if (drag) move(drag, i);
                setDrag(null);
              }}
              onClick={() => setActive(tab.key)}
              onDoubleClick={() => setRenaming(tab.key)}
              onKeyDown={(e) => {
                if (renaming === tab.key) return;
                // Tabs pattern: arrows move between tabs, Delete closes, F2 renames.
                const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
                if (step) {
                  e.preventDefault();
                  const next = tabs[(i + step + tabs.length) % tabs.length];
                  if (next) {
                    setActive(next.key);
                    requestAnimationFrame(() => (document.querySelector(`[data-tab-key="${CSS.escape(next.key)}"]`) as HTMLElement | null)?.focus());
                  }
                } else if (e.key === "Delete") {
                  e.preventDefault();
                  void closeTab(tab.key);
                } else if (e.key === "F2") {
                  e.preventDefault();
                  setRenaming(tab.key);
                }
              }}
              aria-keyshortcuts="Delete Control+Shift+W"
              onAuxClick={(e) => e.button === 1 && void closeTab(tab.key)}
              data-tab-key={tab.key}
              className={`group relative my-1 flex max-w-56 min-w-28 shrink-0 cursor-pointer items-center gap-2 overflow-hidden rounded-md pr-1 pl-3 text-sm ${
                selected ? "bg-primary-subtle font-medium text-text" : "text-muted hover:bg-primary-subtle/60"
              }`}
              title={tab.label}
            >
              <span className="absolute inset-y-0 left-0 w-1" style={{ background: groupColor(group?.color) }} aria-hidden />
              <span className={`size-2 shrink-0 rounded-full ${STATUS_DOT[tab.status]}`} role="img" aria-label={t(`status.${tab.status}`)} />
              {renaming === tab.key ? (
                <RenameInput
                  initial={tab.title ?? ""}
                  placeholder={conn?.name ?? ""}
                  onDone={(title) => {
                    setRenaming(null);
                    if (title === null || !tab.terminalId) return;
                    useTerminals.getState().update(tab.key, { title: title || null });
                    void api.terminalRename(tab.terminalId, title || null).catch(() => undefined);
                  }}
                />
              ) : (
                <span className="min-w-0 flex-1 truncate">{name}</span>
              )}
              {/* Not a button: a tab may not contain controls. Keyboard users
                close the tab with Delete or Ctrl+Shift+W (aria-keyshortcuts). */}
              <span
                className="grid size-6 shrink-0 place-items-center rounded opacity-60 hover:bg-surface hover:opacity-100"
                aria-hidden
                title={`${t("tabs.close")} (Ctrl+Shift+W)`}
                onClick={(e) => {
                  e.stopPropagation();
                  void closeTab(tab.key);
                }}
                data-tab-close
              >
                <X className="size-3.5" />
              </span>
            </div>
          );
        })}
      </div>
      {active && (
        <button
          type="button"
          className="my-1 rounded-md px-2 text-muted hover:bg-primary-subtle hover:text-text"
          aria-label={t("tabs.new")}
          title={`${t("tabs.new")} (Ctrl+Shift+T)`}
          onClick={() => void openTerminal(active.connectionId)}
        >
          <Plus className="size-4" aria-hidden />
        </button>
      )}
      <button
        type="button"
        className="my-1 ml-auto rounded-md px-2 text-muted hover:bg-primary-subtle hover:text-text"
        aria-label={t("menu.find")}
        title={`${t("menu.find")} (Ctrl+Shift+F)`}
        onClick={() => useTermUi.getState().setSearchOpen(true)}
      >
        <Search className="size-4" aria-hidden />
      </button>
    </div>
  );
}

function RenameInput({ initial, placeholder, onDone }: { initial: string; placeholder: string; onDone: (v: string | null) => void }) {
  const { t } = useTranslation("terminal");
  const [value, setValue] = useState(initial);
  return (
    <input
      autoFocus
      value={value}
      maxLength={64}
      placeholder={placeholder}
      aria-label={t("tabs.rename")}
      title={t("tabs.renameHint")}
      className="w-32 rounded border border-control bg-surface px-1 text-sm"
      onChange={(e) => setValue(e.target.value)}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.key === "Enter") onDone(value.trim());
        else if (e.key === "Escape") onDone(null);
      }}
      onBlur={() => onDone(value.trim())}
    />
  );
}

/** Server always visible (RNF-21); sensitive groups stand out. */
function TerminalHeader({ tab }: { tab: Tab }) {
  const { t } = useTranslation("terminal");
  const conn = useData((s) => s.connections.find((c) => c.id === tab.connectionId));
  const group = useData((s) => s.groups.find((g) => g.id === conn?.groupId));
  const session = useData((s) => (tab.sessionId ? s.sessions[tab.sessionId] : undefined));
  return (
    <div
      className="flex h-8 shrink-0 items-center gap-3 border-b border-border bg-surface px-3 text-xs"
      style={{ borderLeft: `4px solid ${groupColor(group?.color)}` }}
      data-terminal-header
    >
      {group?.isSensitive && (
        <span className="flex items-center gap-1 rounded bg-danger/15 px-2 py-0.5 font-semibold tracking-wide text-danger uppercase">
          <ShieldAlert className="size-3.5" aria-hidden />
          {t("sensitive")} · {group.name}
        </span>
      )}
      <span className="truncate font-mono text-text" data-selectable>
        {tab.label}
      </span>
      <span className="ml-auto flex items-center gap-1.5 text-muted">
        <span className={`size-2 rounded-full ${STATUS_DOT[tab.status]}`} aria-hidden />
        {t(`status.${tab.status}`)}
        {tab.status === "running" && session?.connectedAt ? <Elapsed since={session.connectedAt} /> : null}
      </span>
    </div>
  );
}

function Elapsed({ since }: { since: number }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  const s = Math.max(0, Math.floor((now - since) / 1000));
  const pad = (n: number) => String(n).padStart(2, "0");
  return <span className="font-mono tabular-nums">{`${pad(Math.floor(s / 3600))}:${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}`}</span>;
}

function EndedBar({ tab }: { tab: Tab }) {
  const { t } = useTranslation("terminal");
  const errorText = useErrorText();
  const text =
    tab.status === "connecting"
      ? null
      : tab.status === "exited"
        ? tab.exitCode !== null
          ? t("bar.exitedCode", { code: tab.exitCode })
          : t("bar.exited")
        : tab.status === "failed"
          ? `${t("bar.failed")}${tab.error ? ` — ${errorText(tab.error) ?? ""}` : ""}`
          : t("bar.disconnected");
  if (!text) return null;
  return (
    <div className="flex shrink-0 items-center gap-3 border-t border-border bg-surface-raised px-4 py-2 text-sm" role="status" data-terminal-ended>
      <span className={tab.status === "exited" ? "text-muted" : "font-medium text-danger"}>{text}</span>
      <Button variant="primary" className="ml-auto h-8" icon={<RotateCw className="size-4" aria-hidden />} onClick={() => void reconnectTab(tab.key)}>
        {tab.status === "exited" ? t("bar.reopen") : t("bar.reconnect")}
      </Button>
      <Button variant="ghost" className="h-8" onClick={() => void closeTab(tab.key)}>
        {t("bar.close")}
      </Button>
    </div>
  );
}

function SearchBar({ tabKey }: { tabKey: string }) {
  const { t } = useTranslation("terminal");
  const open = useTermUi((s) => s.searchOpen);
  const setOpen = useTermUi((s) => s.setSearchOpen);
  const [query, setQuery] = useState("");
  const [miss, setMiss] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (open) input.current?.focus();
  }, [open, tabKey]);
  if (!open) return null;
  const find = (back: boolean) => {
    const h = handles.get(tabKey);
    if (!h || !query) return;
    const found = back ? h.search.findPrevious(query) : h.search.findNext(query);
    setMiss(!found);
  };
  const close = () => {
    setOpen(false);
    handles.get(tabKey)?.search.clearDecorations();
    handles.get(tabKey)?.focus();
  };
  return (
    <div className="absolute top-2 right-4 z-10 flex items-center gap-1 rounded-lg border border-border bg-surface-raised p-1 shadow-lg" role="search">
      <input
        ref={input}
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setMiss(false);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") find(e.shiftKey);
          else if (e.key === "Escape") close();
        }}
        placeholder={t("search.placeholder")}
        aria-label={t("search.placeholder")}
        aria-invalid={miss || undefined}
        className={`h-8 w-56 rounded-md border bg-surface px-2 text-sm ${miss ? "border-danger" : "border-border"}`}
      />
      {miss && <span className="px-1 text-xs text-danger">{t("search.none")}</span>}
      <IconButton label={t("search.previous")} onClick={() => find(true)}>
        <ChevronUp className="size-4" aria-hidden />
      </IconButton>
      <IconButton label={t("search.next")} onClick={() => find(false)}>
        <ChevronDown className="size-4" aria-hidden />
      </IconButton>
      <IconButton label={t("search.close")} onClick={close}>
        <X className="size-4" aria-hidden />
      </IconButton>
    </div>
  );
}

function IconButton({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <button type="button" className="rounded-md p-1.5 text-muted hover:bg-primary-subtle hover:text-text" aria-label={label} title={label} onClick={onClick}>
      {children}
    </button>
  );
}

function ContextMenu() {
  const { t } = useTranslation("terminal");
  const menu = useTermUi((s) => s.menu);
  const navigate = useNavigate();
  const tab = useTerminals((s) => s.tabs.find((x) => x.key === menu?.tabKey));
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!menu) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      if (e instanceof MouseEvent && ref.current?.contains(e.target as Node)) return;
      useTermUi.setState({ menu: null });
    };
    window.addEventListener("mousedown", close, true);
    window.addEventListener("keydown", close, true);
    window.addEventListener("blur", close);
    ref.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
    return () => {
      window.removeEventListener("mousedown", close, true);
      window.removeEventListener("keydown", close, true);
      window.removeEventListener("blur", close);
    };
  }, [menu]);
  if (!menu) return null;
  const h = handles.get(menu.tabKey);
  const run = (f: () => void) => () => {
    useTermUi.setState({ menu: null });
    f();
    h?.focus();
  };
  const items: { label: string; action?: () => void; shortcut?: string }[] = [
    {
      label: t("menu.copy"),
      shortcut: "Ctrl+Shift+C",
      action: h?.term.hasSelection() ? () => void h.copy() : undefined,
    },
    {
      label: t("menu.paste"),
      shortcut: "Ctrl+Shift+V",
      action: h ? () => void h.paste() : undefined,
    },
    {
      label: t("menu.selectAll"),
      action: h ? () => h.term.selectAll() : undefined,
    },
    {
      label: t("menu.find"),
      shortcut: "Ctrl+Shift+F",
      action: () => useTermUi.getState().setSearchOpen(true),
    },
    { label: t("menu.clear"), action: h ? () => h.term.clear() : undefined },
    {
      label: t("menu.files"),
      action: tab ? () => void navigate(`/transfer?connection=${tab.connectionId}`) : undefined,
    },
  ];
  return (
    <div
      ref={ref}
      role="menu"
      aria-label={t("menu.label")}
      className="fixed z-50 min-w-56 rounded-lg border border-border bg-surface-raised py-1 text-sm shadow-xl"
      style={{
        left: Math.min(menu.x, window.innerWidth - 240),
        top: Math.min(menu.y, window.innerHeight - 240),
      }}
    >
      {items.map((it) => (
        <button
          key={it.label}
          type="button"
          role="menuitem"
          disabled={!it.action}
          onClick={it.action ? run(it.action) : undefined}
          className="flex w-full items-center justify-between gap-6 px-3 py-1.5 text-left hover:bg-primary-subtle disabled:opacity-40 disabled:hover:bg-transparent"
        >
          <span>{it.label}</span>
          {it.shortcut && <span className="text-xs text-muted">{it.shortcut}</span>}
        </button>
      ))}
    </div>
  );
}

const PREVIEW_MAX = 4000;

/** Multi-line paste: show what goes where before sending it (RF-TERM-04). */
function PasteDialog() {
  const { t } = useTranslation(["terminal", "common"]);
  const req = useTermUi((s) => s.paste);
  const conn = useData((s) => s.connections.find((c) => c.id === req?.connectionId));
  const group = useData((s) => s.groups.find((g) => g.id === conn?.groupId));
  if (!req) return null;
  const lines = req.text
    .replace(/\r\n/g, "\n")
    .replace(/\n$/, "")
    .split(/[\r\n]/).length;
  const close = () => {
    useTermUi.setState({ paste: null });
    requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-terminal-key] textarea:not([disabled])")?.focus());
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && close()}
      title={t("paste.title", { count: lines })}
      tone={group?.isSensitive ? "danger" : "warning"}
      size="lg"
      footer={
        <>
          <Button autoFocus onClick={close}>
            {t("common:actions.cancel")}
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              const go = req.onConfirm;
              close();
              go();
            }}
          >
            {t("paste.confirm")}
          </Button>
        </>
      }
    >
      <p className="text-sm text-muted">{t("paste.target")}</p>
      <p className="mt-1 flex flex-wrap items-center gap-2 font-mono text-sm font-semibold" data-paste-target>
        {group?.isSensitive && (
          <span className="flex items-center gap-1 rounded bg-danger/15 px-2 py-0.5 font-sans text-xs tracking-wide text-danger uppercase">
            <ShieldAlert className="size-3.5" aria-hidden />
            {t("sensitive")} · {group.name}
          </span>
        )}
        {req.label}
      </p>
      <p className="mt-3 text-sm text-warning">{t("paste.warning")}</p>
      <pre className="mt-3 max-h-72 overflow-auto rounded-lg border border-border bg-bg p-3 font-mono text-xs whitespace-pre-wrap" data-selectable>
        {req.text.slice(0, PREVIEW_MAX)}
      </pre>
      <p className="mt-2 text-xs text-muted">
        {t("paste.chars", { count: req.text.length })}
        {req.text.length > PREVIEW_MAX ? ` · ${t("paste.truncated")}` : ""}
      </p>
    </Dialog>
  );
}

function LinkDialog() {
  const { t } = useTranslation(["terminal", "common"]);
  const uri = useTermUi((s) => s.link);
  if (!uri) return null;
  const allowed = /^https?:\/\//i.test(uri);
  const close = () => useTermUi.setState({ link: null });
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && close()}
      title={t("link.title")}
      tone="warning"
      footer={
        <>
          <Button autoFocus onClick={close}>
            {t("common:actions.cancel")}
          </Button>
          <Button
            variant="primary"
            disabled={!allowed}
            onClick={() => {
              close();
              void api.openExternalUrl(uri).catch(() => toast({ tone: "error", title: t("link.notAllowed") }));
            }}
          >
            {t("link.confirm")}
          </Button>
        </>
      }
    >
      <p className="text-sm text-muted">{allowed ? t("link.body") : t("link.notAllowed")}</p>
      <p className="mt-3 rounded-lg border border-border bg-bg p-3 font-mono text-sm break-all" data-selectable>
        {uri}
      </p>
    </Dialog>
  );
}
