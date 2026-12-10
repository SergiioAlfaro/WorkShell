import { create } from "zustand";

import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { TransferProtocol } from "@/shared/ipc/bindings/TransferProtocol";

export type RemoteStatus = "idle" | "connecting" | "ready" | "error" | "lost";

export interface RemotePanel {
  connectionId: string | null;
  sessionId: string | null;
  label: string;
  home: string | null;
  /** Current folder (SFTP) or upload destination (SCP-only mode). */
  path: string | null;
  /** `scp`: no listing (server without SFTP or connection set to SCP). */
  protocol: TransferProtocol | null;
  status: RemoteStatus;
  error: AppError | null;
}

/**
 * Where each panel is, kept while navigating between pages. Cleared on lock
 * (the backend also closes the remote panel then).
 */
interface PanelStore {
  localHome: string | null;
  localPath: string | null;
  remote: RemotePanel;
  showHidden: boolean;
  /** Bumped when a transfer ends, so panels read their folder again. */
  reload: { local: number; remote: number };
  setLocal: (path: string, home?: string) => void;
  setRemote: (patch: Partial<RemotePanel>) => void;
  toggleHidden: () => void;
  bump: (side: "local" | "remote") => void;
  clear: () => void;
}

export const EMPTY_REMOTE: RemotePanel = {
  connectionId: null,
  sessionId: null,
  label: "",
  home: null,
  path: null,
  protocol: null,
  status: "idle",
  error: null,
};

export const usePanels = create<PanelStore>((set) => ({
  localHome: null,
  localPath: null,
  remote: EMPTY_REMOTE,
  showHidden: false,
  reload: { local: 0, remote: 0 },
  setLocal: (localPath, home) => set((st) => ({ localPath, localHome: home ?? st.localHome })),
  setRemote: (patch) => set((st) => ({ remote: { ...st.remote, ...patch } })),
  toggleHidden: () => set((st) => ({ showHidden: !st.showHidden })),
  bump: (side) => set((st) => ({ reload: { ...st.reload, [side]: st.reload[side] + 1 } })),
  clear: () => set({ localHome: null, localPath: null, remote: EMPTY_REMOTE }),
}));
