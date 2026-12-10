import { Lock, Moon, PanelLeftClose, PanelLeftOpen, Sun, Timer } from "lucide-react";
import { useEffect, Suspense } from "react";
import { useTranslation } from "react-i18next";
import { NavLink, Outlet, useLocation, useNavigate } from "react-router";

import { useData } from "@/app/dataStore";
import { useAppStore } from "@/app/store";
import { AuthRetryDialog } from "@/features/sessions/authRetry";
import { PromptHost } from "@/features/sessions/PromptHost";
import { SessionEvents } from "@/features/sessions/SessionEvents";
import { TerminalEvents } from "@/features/terminal/TerminalEvents";
import { TerminalWorkspace } from "@/features/terminal/TerminalWorkspace";
import { TransferEvents } from "@/features/transfer/TransferEvents";
import { isFinished, useTransfers } from "@/features/transfer/transferStore";
import { Toaster } from "@/shared/ui/toast";
import { useActivityPing } from "@/shared/hooks/useActivityPing";
import { useUpdatePrefs } from "@/shared/hooks/usePrefs";
import { api } from "@/shared/ipc/client";
import { Logo } from "@/shared/ui/Logo";

import { BulkEvents } from "@/features/bulk/BulkEvents";
import { FOOTER_NAV, ICON_TRANSFERS, MAIN_NAV, type NavItem } from "./navigation";

const LOCK_SHORTCUT = "Ctrl+L / Ctrl+Shift+L";

/** Keys typed in a terminal belong to the server (UI_UX §5). */
const inTerminal = (e: KeyboardEvent) => (e.target as Element | null)?.closest?.(".xterm") != null;

export function AppShell() {
  const { t } = useTranslation(["nav", "common"]);
  const collapsed = useAppStore((s) => s.prefs.sidebarCollapsed);
  const update = useUpdatePrefs();
  const navigate = useNavigate();
  const onTerminal = useLocation().pathname === "/terminal";
  useActivityPing(true);

  // Global shortcuts (UI_UX §5). Ctrl+1..8 sections, Ctrl+L lock, Ctrl+B sidebar.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // F1: help, except inside a terminal (programs such as mc use it).
      if (e.key === "F1" && !e.ctrlKey && !e.altKey && !e.shiftKey && !inTerminal(e)) {
        e.preventDefault();
        void navigate("/help");
        return;
      }
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      const k = e.key.toLowerCase();
      // Ctrl+Shift+L locks from anywhere, including a terminal.
      if (k === "l" && e.shiftKey) {
        e.preventDefault();
        void api.vaultLock();
        return;
      }
      if (inTerminal(e)) return;
      if (k === "l" && !e.shiftKey) {
        e.preventDefault();
        void api.vaultLock();
      } else if (k === "b" && !e.shiftKey) {
        e.preventDefault();
        void update({ sidebarCollapsed: !useAppStore.getState().prefs.sidebarCollapsed });
      } else if (k === "," && !e.shiftKey) {
        e.preventDefault();
        void navigate("/settings");
      } else if (/^[1-8]$/.test(k)) {
        const item = MAIN_NAV[Number(k) - 1];
        if (item) {
          e.preventDefault();
          void navigate(item.path);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate, update]);

  return (
    <div className="flex h-full flex-col">
      <div className="flex min-h-0 flex-1">
        <aside
          className={`flex shrink-0 flex-col border-r border-border bg-surface transition-[width] duration-200 ${collapsed ? "w-16" : "w-60"}`}
        >
          <div className="flex h-14 items-center gap-2 border-b border-border px-4">
            <Logo className="size-7 shrink-0" />
            {!collapsed && <span className="truncate font-semibold tracking-tight">{t("common:appName")}</span>}
          </div>
          <nav aria-label={t("main")} className="flex flex-1 flex-col gap-1 overflow-y-auto p-2">
            {MAIN_NAV.map((item) => (
              <NavEntry key={item.path} item={item} collapsed={collapsed} />
            ))}
            <div className="mt-auto flex flex-col gap-1 border-t border-border pt-2">
              {FOOTER_NAV.map((item) => (
                <NavEntry key={item.path} item={item} collapsed={collapsed} />
              ))}
              <button
                type="button"
                onClick={() => update({ sidebarCollapsed: !collapsed })}
                className="flex h-9 items-center gap-3 rounded-lg px-3 text-sm text-muted hover:bg-primary-subtle hover:text-text"
                aria-label={collapsed ? t("expand") : t("collapse")}
                title={collapsed ? t("expand") : t("collapse")}
              >
                {collapsed ? <PanelLeftOpen className="size-4 shrink-0" aria-hidden /> : <PanelLeftClose className="size-4 shrink-0" aria-hidden />}
                {!collapsed && <span>{t("collapse")}</span>}
              </button>
            </div>
          </nav>
        </aside>
        <div className="flex min-w-0 flex-1 flex-col">
          <Header />
          <main className={`min-h-0 flex-1 overflow-y-auto p-6 ${onTerminal ? "hidden" : ""}`}>
            <Suspense fallback={null}>
              <Outlet />
            </Suspense>
          </main>
          <TerminalWorkspace visible={onTerminal} />
        </div>
      </div>
      <StatusBar />
      <PromptHost />
      <AuthRetryDialog />
      <SessionEvents />
      <TerminalEvents />
      <TransferEvents />
      <BulkEvents />
      <Toaster />
    </div>
  );
}

function NavEntry({ item, collapsed }: { item: NavItem; collapsed: boolean }) {
  const { t } = useTranslation("nav");
  const Icon = item.icon;
  const label = t(item.key);
  return (
    <NavLink
      to={item.path}
      end={item.path === "/"}
      title={collapsed ? label : undefined}
      className={({ isActive }) =>
        `flex h-9 items-center gap-3 rounded-lg px-3 text-sm transition-colors ${
          isActive ? "bg-primary-subtle font-medium text-primary" : "text-muted hover:bg-primary-subtle hover:text-text"
        }`
      }
    >
      <Icon className="size-4 shrink-0" aria-hidden />
      {!collapsed && <span className={`truncate ${item.ready ? "" : "opacity-70"}`}>{label}</span>}
    </NavLink>
  );
}

function Header() {
  const { t } = useTranslation(["nav", "common"]);
  const location = useLocation();
  const update = useUpdatePrefs();
  useAppStore((s) => s.prefs.theme);
  const dark = document.documentElement.dataset["theme"] === "dark";
  const item = [...MAIN_NAV, ...FOOTER_NAV].find((i) => i.path === location.pathname);
  return (
    <header className="flex h-14 shrink-0 items-center justify-between border-b border-border bg-surface px-6">
      <h1 className="text-base font-semibold">{item ? t(item.key) : ""}</h1>
      <div className="flex items-center gap-1">
        <button
          type="button"
          className="rounded-lg p-2 text-muted hover:bg-primary-subtle hover:text-text"
          aria-label={t("common:theme.toggle")}
          title={t("common:theme.toggle")}
          onClick={() => update({ theme: dark ? "light" : "dark" })}
        >
          {dark ? <Sun className="size-4" aria-hidden /> : <Moon className="size-4" aria-hidden />}
        </button>
        <button
          type="button"
          className="flex items-center gap-2 rounded-lg px-3 py-2 text-sm text-muted hover:bg-primary-subtle hover:text-text"
          onClick={() => void api.vaultLock()}
          title={LOCK_SHORTCUT}
        >
          <Lock className="size-4" aria-hidden />
          {t("common:actions.lock")}
        </button>
      </div>
    </header>
  );
}

function StatusBar() {
  const { t } = useTranslation();
  const minutes = useAppStore((s) => s.autoLockMinutes);
  const connected = useData((s) => Object.values(s.sessions).filter((x) => x.state === "connected").length);
  const transfers = useTransfers((s) => s.transfers.filter((x) => !isFinished(x)).length);
  const navigate = useNavigate();
  return (
    <footer className="flex h-7 shrink-0 items-center gap-4 border-t border-border bg-surface px-4 text-xs text-muted">
      <button type="button" className="flex items-center gap-1.5 hover:text-text" onClick={() => void navigate("/connections")}>
        <span className={`size-2 rounded-full ${connected ? "bg-success" : "bg-border"}`} aria-hidden />
        {t("statusBar.sessions", { count: connected })}
      </button>
      <button type="button" className="flex items-center gap-1.5 hover:text-text" onClick={() => void navigate("/transfer")}>
        <ICON_TRANSFERS className="size-3" aria-hidden />
        {t("statusBar.transfers", { count: transfers })}
      </button>
      {minutes !== null && (
        <span className="ml-auto flex items-center gap-1.5">
          <Timer className="size-3" aria-hidden />
          {minutes > 0 ? t("statusBar.lockedIn", { minutes }) : t("statusBar.autoLockOff")}
        </span>
      )}
    </footer>
  );
}
