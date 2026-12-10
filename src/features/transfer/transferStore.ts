import { create } from "zustand";

import type { TransferInfo } from "@/shared/ipc/bindings/TransferInfo";

/** The transfer queue, kept in sync with `sshm://transfer` events. */
interface TransferStore {
  transfers: TransferInfo[];
  load: (list: TransferInfo[]) => void;
  apply: (t: TransferInfo) => void;
  remove: (id: string | null) => void;
  clear: () => void;
}

const FINISHED = new Set(["completed", "partial", "failed", "cancelled", "interrupted"]);
export const isFinished = (t: TransferInfo) => FINISHED.has(t.state);

export const useTransfers = create<TransferStore>((set) => ({
  transfers: [],
  load: (transfers) => set({ transfers }),
  apply: (t) =>
    set((st) => {
      const i = st.transfers.findIndex((x) => x.id === t.id);
      if (i < 0) return { transfers: [...st.transfers, t] };
      const transfers = [...st.transfers];
      transfers[i] = t;
      return { transfers };
    }),
  /** `null`: every finished transfer. */
  remove: (id) => set((st) => ({ transfers: st.transfers.filter((t) => !isFinished(t) || (id !== null && t.id !== id)) })),
  clear: () => set({ transfers: [] }),
}));
