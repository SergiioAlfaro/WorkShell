import { create } from "zustand";

import type { BulkOutputEvent } from "@/shared/ipc/bindings/BulkOutputEvent";
import type { BulkRun } from "@/shared/ipc/bindings/BulkRun";

import { appendOutput, EMPTY_SELECTION, type Selection } from "./bulk";

/** Bulk runs (kept in sync with `sshm://bulk` events) and the selection. */
export type BulkTab = "command" | "upload" | "download";

interface BulkStore {
  runs: BulkRun[];
  selection: Selection;
  tab: BulkTab;
  setTab: (t: BulkTab) => void;
  /** Command being written (kept when leaving the page). */
  commandDraft: string;
  setCommandDraft: (c: string) => void;
  /** The run whose failed servers the next command run repeats. */
  retryOf: string | null;
  /** Prepares a retry: failed servers selected, same command, to confirm. */
  prepareRetry: (run: BulkRun, failed: string[]) => void;
  /** A run was started from the UI. */
  started: (run: BulkRun) => void;
  load: (runs: BulkRun[]) => void;
  apply: (run: BulkRun) => void;
  output: (e: BulkOutputEvent) => void;
  remove: (id: string) => void;
  select: (s: Selection) => void;
  clear: () => void;
}

export const useBulk = create<BulkStore>((set) => ({
  runs: [],
  selection: EMPTY_SELECTION,
  tab: "command",
  setTab: (tab) => set({ tab }),
  commandDraft: "",
  setCommandDraft: (commandDraft) => set({ commandDraft, retryOf: null }),
  retryOf: null,
  prepareRetry: (run, failed) =>
    set({
      tab: "command",
      commandDraft: run.command ?? "",
      retryOf: run.id,
      selection: { groups: [], servers: failed, excluded: [] },
    }),
  started: (run) =>
    set((st) => ({
      retryOf: null,
      runs: st.runs.some((r) => r.id === run.id) ? st.runs : [run, ...st.runs],
    })),
  load: (runs) => set({ runs: [...runs].sort((a, b) => b.createdAt - a.createdAt) }),
  apply: (run) =>
    set((st) => {
      const i = st.runs.findIndex((r) => r.id === run.id);
      if (i < 0) return { runs: [run, ...st.runs] };
      const runs = [...st.runs];
      runs[i] = run;
      return { runs };
    }),
  output: (e) =>
    set((st) => {
      const i = st.runs.findIndex((r) => r.id === e.runId);
      const run = st.runs[i];
      if (!run) return st;
      const items = run.items.map((item) => {
        if (item.connectionId !== e.connectionId) return item;
        const next = appendOutput(item[e.stream], e.offset, e.data);
        return next === null ? item : { ...item, [e.stream]: next };
      });
      const runs = [...st.runs];
      runs[i] = { ...run, items };
      return { runs };
    }),
  remove: (id) => set((st) => ({ runs: st.runs.filter((r) => r.id !== id) })),
  select: (selection) => set({ selection }),
  clear: () => set({ runs: [], selection: EMPTY_SELECTION, commandDraft: "", retryOf: null, tab: "command" }),
}));
