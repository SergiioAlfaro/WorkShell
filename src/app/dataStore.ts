import { create } from "zustand";

import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { Group } from "@/shared/ipc/bindings/Group";
import type { SessionInfo } from "@/shared/ipc/bindings/SessionInfo";
import { api } from "@/shared/ipc/client";

/**
 * Connections, groups and live sessions, shared by Connections, Dashboard
 * and the status bar. Sessions are kept up to date by `sshm://session`
 * events; the store is cleared on lock.
 */
interface DataStore {
  connections: Connection[];
  groups: Group[];
  sessions: Record<string, SessionInfo>;
  loaded: boolean;
  refresh: () => Promise<void>;
  upsertConnection: (c: Connection) => void;
  removeConnection: (id: string) => void;
  applySession: (s: SessionInfo) => void;
  clear: () => void;
}

export const useData = create<DataStore>((set) => ({
  connections: [],
  groups: [],
  sessions: {},
  loaded: false,
  refresh: async () => {
    const [connections, groups, sessions] = await Promise.all([api.connectionsList(), api.groupsList(), api.sessionsList()]);
    set({ connections, groups, sessions: Object.fromEntries(sessions.map((s) => [s.id, s])), loaded: true });
  },
  upsertConnection: (c) =>
    set((st) => {
      const exists = st.connections.some((x) => x.id === c.id);
      const connections = exists ? st.connections.map((x) => (x.id === c.id ? c : x)) : [...st.connections, c];
      connections.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }));
      return { connections };
    }),
  removeConnection: (id) => set((st) => ({ connections: st.connections.filter((c) => c.id !== id) })),
  applySession: (s) =>
    set((st) => {
      const sessions = { ...st.sessions };
      // Failed and closed sessions leave the live list (failures are shown as toasts).
      if (s.state === "closed" || s.state === "failed") delete sessions[s.id];
      else sessions[s.id] = s;
      // The backend updates lastConnectedAt on connect: mirror it locally.
      const connections =
        s.state === "connected"
          ? st.connections.map((c) => (c.id === s.connectionId ? { ...c, lastConnectedAt: s.connectedAt } : c))
          : st.connections;
      return { sessions, connections };
    }),
  clear: () => set({ connections: [], groups: [], sessions: {}, loaded: false }),
}));

export function sessionsFor(sessions: Record<string, SessionInfo>, connectionId: string): SessionInfo[] {
  return Object.values(sessions)
    .filter((s) => s.connectionId === connectionId)
    .sort((a, b) => a.startedAt - b.startedAt);
}
