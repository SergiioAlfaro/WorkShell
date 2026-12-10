import { create } from "zustand";

import type { MonitorEvent } from "@/shared/ipc/bindings/MonitorEvent";
import type { Sample } from "@/shared/ipc/bindings/Sample";

/** CPU history kept per session (UI_UX §3.8: last 5 minutes). */
export const CPU_WINDOW_MS = 5 * 60 * 1000;

export interface CpuPoint {
  t: number;
  v: number;
}

export interface MonitorEntry {
  last: Sample | null;
  cpu: CpuPoint[];
  /** The latest probe failed at this time (the sample shown is older). */
  failedAt: number | null;
  failCode: string | null;
  ended: boolean;
}

const EMPTY: MonitorEntry = { last: null, cpu: [], failedAt: null, failCode: null, ended: false };

interface MonitorStore {
  entries: Record<string, MonitorEntry>;
  apply: (sessionId: string, e: MonitorEvent) => void;
  forget: (sessionId: string) => void;
  clear: () => void;
}

export function applyEvent(prev: MonitorEntry, e: MonitorEvent): MonitorEntry {
  switch (e.type) {
    case "sample": {
      const s = e.sample;
      const cpu = prev.cpu.filter((p) => p.t >= s.takenAt - CPU_WINDOW_MS);
      if (s.cpu.state === "available") cpu.push({ t: s.takenAt, v: s.cpu.value.usagePercent });
      return { last: s, cpu, failedAt: null, failCode: null, ended: false };
    }
    case "probe_failed":
      return { ...prev, failedAt: e.at, failCode: e.code };
    case "ended":
      return { ...prev, ended: true };
  }
}

export const useMonitor = create<MonitorStore>((set) => ({
  entries: {},
  apply: (sessionId, e) => set((st) => ({ entries: { ...st.entries, [sessionId]: applyEvent(st.entries[sessionId] ?? EMPTY, e) } })),
  forget: (sessionId) =>
    set((st) => {
      const entries = { ...st.entries };
      delete entries[sessionId];
      return { entries };
    }),
  clear: () => set({ entries: {} }),
}));

/**
 * A sample is shown as old (dimmed, with its age) once three intervals have
 * passed without a new one, or as soon as a probe fails (RF-MON-05).
 */
export function isStale(entry: MonitorEntry, now: number, intervalMs: number): boolean {
  if (!entry.last) return false;
  return entry.failedAt !== null || entry.ended || now - entry.last.takenAt > 3 * intervalMs;
}
