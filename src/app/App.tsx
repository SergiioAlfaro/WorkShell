import { lazy, useEffect, useState } from "react";
import { HashRouter, Route, Routes } from "react-router";

import { useBulk } from "@/features/bulk/bulkStore";
import { DashboardPage } from "@/features/dashboard/DashboardPage";
import { useMonitor } from "@/features/monitor/monitorStore";
import { Onboarding } from "@/features/lock/Onboarding";
import { UnlockScreen } from "@/features/lock/UnlockScreen";
import { useTerminals } from "@/features/terminal/terminalStore";
import { usePanels } from "@/features/transfer/panelStore";
import { useTransfers } from "@/features/transfer/transferStore";
import { AppShell } from "@/features/shell/AppShell";
import { ComingSoon } from "@/features/shell/ComingSoon";
import { FOOTER_NAV, MAIN_NAV } from "@/features/shell/navigation";
import { useApplyPrefs } from "@/shared/hooks/usePrefs";
import { api } from "@/shared/ipc/client";

import { useData } from "./dataStore";
import { useSettings } from "./settingsStore";
import { useAppStore } from "./store";

// Sections load when first opened: less JavaScript at start-up (RNF-10/12).
const ConnectionsPage = lazy(() => import("@/features/connections/ConnectionsPage").then((m) => ({ default: m.ConnectionsPage })));
const HistoryPage = lazy(() => import("@/features/history/HistoryPage").then((m) => ({ default: m.HistoryPage })));
const MonitorPage = lazy(() => import("@/features/monitor/MonitorPage").then((m) => ({ default: m.MonitorPage })));
const SettingsPage = lazy(() => import("@/features/settings/SettingsPage").then((m) => ({ default: m.SettingsPage })));
const HelpPage = lazy(() => import("@/features/help/HelpPage").then((m) => ({ default: m.HelpPage })));
const BulkPage = lazy(() => import("@/features/bulk/BulkPage").then((m) => ({ default: m.BulkPage })));
const TransferPage = lazy(() => import("@/features/transfer/TransferPage").then((m) => ({ default: m.TransferPage })));

/** Root: decides between onboarding, unlock screen and the application. */
export function App() {
  useApplyPrefs();
  const phase = useAppStore((s) => s.phase);
  const setPhase = useAppStore((s) => s.setPhase);
  const setPrefs = useAppStore((s) => s.setPrefs);
  const locked = useAppStore((s) => s.locked);
  const setAutoLock = useAppStore((s) => s.setAutoLockMinutes);
  const [retryAfterMs, setRetryAfterMs] = useState<number | null>(null);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void (async () => {
      setPrefs(await api.prefsGet());
      const status = await api.vaultStatus();
      setRetryAfterMs(status.retryAfterMs);
      setPhase(status.state);
      unlisten = await api.onLocked((e) => (e.reason === "reset" ? setPhase("uninitialized") : locked(e.reason)));
    })();
    return () => unlisten?.();
  }, [setPhase, setPrefs, locked]);

  useEffect(() => {
    if (phase === "unlocked") {
      void useSettings.getState().load().catch(() => undefined);
      void useData.getState().refresh().catch(() => undefined);
    } else {
      // Nothing about servers or sessions stays in memory while locked.
      useData.getState().clear();
      useTerminals.getState().clear();
      useTransfers.getState().clear();
      useBulk.getState().clear();
      usePanels.getState().clear();
      useMonitor.getState().clear();
      useSettings.getState().clear();
    }
  }, [phase, setAutoLock]);

  if (phase === "loading") return null;
  if (phase === "uninitialized") return <Onboarding />;
  if (phase === "locked") return <UnlockScreen initialRetryAfterMs={retryAfterMs} />;

  return (
    <HashRouter>
      <Routes>
        <Route element={<AppShell />}>
          <Route index element={<DashboardPage />} />
          <Route path="settings" element={<SettingsPage />} />
          <Route path="connections" element={<ConnectionsPage />} />
          <Route path="groups" element={<ConnectionsPage />} />
          {/* The terminal workspace lives in the shell so it survives navigation. */}
          <Route path="terminal" element={null} />
          <Route path="transfer" element={<TransferPage />} />
          <Route path="monitor" element={<MonitorPage />} />
          <Route path="history" element={<HistoryPage />} />
          <Route path="bulk" element={<BulkPage />} />
          <Route path="help" element={<HelpPage />} />
          {[...MAIN_NAV, ...FOOTER_NAV]
            .filter((i) => !i.ready)
            .map((i) => (
              <Route key={i.path} path={i.path.slice(1)} element={<ComingSoon item={i} />} />
            ))}
          <Route path="*" element={<DashboardPage />} />
        </Route>
      </Routes>
    </HashRouter>
  );
}
