import { create } from "zustand";

import { useData } from "@/app/dataStore";
import { ensureSession } from "@/features/sessions/ensureSession";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { TerminalInfo } from "@/shared/ipc/bindings/TerminalInfo";
import { api, toAppError } from "@/shared/ipc/client";

export type TabStatus = "connecting" | "running" | "exited" | "disconnected" | "failed";

/**
 * A terminal tab. `key` is stable for the life of the tab; `terminalId`
 * changes when the tab reconnects (the screen content is kept).
 */
export interface Tab {
  key: string;
  connectionId: string;
  /** `name (user@host:port)`: always shown in the header (RNF-21). */
  label: string;
  terminalId: string | null;
  sessionId: string | null;
  status: TabStatus;
  exitCode: number | null;
  title: string | null;
  error: AppError | null;
  /** Increments on every reconnection (the view prints a separator). */
  epoch: number;
}

interface TerminalStore {
  tabs: Tab[];
  activeKey: string | null;
  /** Rebuilds the tabs from the backend after unlocking. */
  load: (list: TerminalInfo[]) => void;
  /** Applies a `sshm://terminal` event. Never creates tabs. */
  apply: (info: TerminalInfo) => void;
  add: (tab: Tab) => void;
  update: (key: string, patch: Partial<Tab>) => void;
  remove: (key: string) => void;
  setActive: (key: string | null) => void;
  move: (key: string, toIndex: number) => void;
  clear: () => void;
}

const statusOf = (s: TerminalInfo["state"]): TabStatus => (s === "running" ? "running" : s === "exited" ? "exited" : "disconnected");

let seq = 0;
export const newTabKey = () => `tab-${Date.now().toString(36)}-${(seq++).toString(36)}`;

export const useTerminals = create<TerminalStore>((set) => ({
  tabs: [],
  activeKey: null,
  load: (list) =>
    set((st) => {
      const tabs: Tab[] = list
        .filter((i) => i.state !== "closed")
        .map((i) => ({
          key: newTabKey(),
          connectionId: i.connectionId,
          label: i.label,
          terminalId: i.id,
          sessionId: i.sessionId,
          status: statusOf(i.state),
          exitCode: i.exitCode,
          title: i.title,
          error: null,
          epoch: 0,
        }));
      return { tabs, activeKey: st.activeKey && tabs.some((t) => t.key === st.activeKey) ? st.activeKey : (tabs[0]?.key ?? null) };
    }),
  apply: (info) =>
    set((st) => {
      const tab = st.tabs.find((t) => t.terminalId === info.id);
      if (!tab) return st;
      if (info.state === "closed") {
        const tabs = st.tabs.filter((t) => t.key !== tab.key);
        return { tabs, activeKey: nextActive(st.tabs, st.activeKey, tab.key) };
      }
      return {
        tabs: st.tabs.map((t) =>
          t.key === tab.key ? { ...t, status: statusOf(info.state), exitCode: info.exitCode, title: info.title, label: info.label } : t,
        ),
      };
    }),
  add: (tab) => set((st) => ({ tabs: [...st.tabs, tab], activeKey: tab.key })),
  update: (key, patch) => set((st) => ({ tabs: st.tabs.map((t) => (t.key === key ? { ...t, ...patch } : t)) })),
  remove: (key) => set((st) => ({ tabs: st.tabs.filter((t) => t.key !== key), activeKey: nextActive(st.tabs, st.activeKey, key) })),
  setActive: (activeKey) => set({ activeKey }),
  move: (key, toIndex) =>
    set((st) => {
      const from = st.tabs.findIndex((t) => t.key === key);
      if (from < 0) return st;
      const tabs = [...st.tabs];
      const [tab] = tabs.splice(from, 1);
      tabs.splice(Math.max(0, Math.min(toIndex, tabs.length)), 0, tab!);
      return { tabs };
    }),
  clear: () => set({ tabs: [], activeKey: null }),
}));

/** After closing `closing`, activate its right neighbour (or the left one). */
function nextActive(tabs: Tab[], active: string | null, closing: string): string | null {
  if (active !== closing) return active;
  const i = tabs.findIndex((t) => t.key === closing);
  const rest = tabs.filter((t) => t.key !== closing);
  return rest[Math.min(i, rest.length - 1)]?.key ?? null;
}

const DEFAULT_COLS = 80;
const DEFAULT_ROWS = 24;

/** Opens a terminal tab for a connection and activates it. */
export async function openTerminal(connectionId: string): Promise<void> {
  const conn = useData.getState().connections.find((c) => c.id === connectionId);
  const key = newTabKey();
  useTerminals.getState().add({
    key,
    connectionId,
    label: conn ? `${conn.name} (${conn.username}@${conn.host}:${conn.port})` : connectionId,
    terminalId: null,
    sessionId: null,
    status: "connecting",
    exitCode: null,
    title: null,
    error: null,
    epoch: 0,
  });
  await connectTab(key);
}

/** Reconnects a tab (new shell, same screen). */
export async function reconnectTab(key: string): Promise<void> {
  const tab = useTerminals.getState().tabs.find((t) => t.key === key);
  if (!tab) return;
  useTerminals.getState().update(key, { status: "connecting", error: null });
  await connectTab(key, tab.terminalId);
}

async function connectTab(key: string, previous: string | null = null): Promise<void> {
  const store = useTerminals.getState();
  const tab = store.tabs.find((t) => t.key === key);
  if (!tab) return;
  try {
    const { sessionId, adopt } = await ensureSession(tab.connectionId);
    const info = await api.terminalOpen(sessionId, DEFAULT_COLS, DEFAULT_ROWS, adopt);
    if (!useTerminals.getState().tabs.some((t) => t.key === key)) {
      // The tab was closed while connecting.
      void api.terminalClose(info.id).catch(() => undefined);
      return;
    }
    useTerminals.getState().update(key, {
      terminalId: info.id,
      sessionId,
      label: info.label,
      status: "running",
      exitCode: null,
      epoch: tab.epoch + (previous ? 1 : 0),
      title: tab.title,
    });
    if (tab.title) void api.terminalRename(info.id, tab.title).catch(() => undefined);
    // The old terminal is released only now, so its "closed" event no
    // longer matches the tab.
    if (previous) void api.terminalClose(previous).catch(() => undefined);
  } catch (e) {
    useTerminals.getState().update(key, { status: "failed", error: toAppError(e) });
  }
}

/** Closes a tab and its remote shell. */
export async function closeTab(key: string): Promise<void> {
  const tab = useTerminals.getState().tabs.find((t) => t.key === key);
  if (!tab) return;
  useTerminals.getState().remove(key);
  if (tab.terminalId) await api.terminalClose(tab.terminalId).catch(() => undefined);
}
