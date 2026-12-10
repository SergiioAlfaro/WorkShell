import { create } from "zustand";

import type { LockReason } from "@/shared/ipc/bindings/LockReason";
import type { Prefs } from "@/shared/ipc/bindings/Prefs";
import type { VaultStateName } from "@/shared/ipc/bindings/VaultStateName";

type Phase = "loading" | VaultStateName;

interface AppStore {
  phase: Phase;
  lastLockReason: LockReason | null;
  prefs: Prefs;
  autoLockMinutes: number | null;
  setPhase: (p: Phase) => void;
  locked: (reason: LockReason | null) => void;
  setPrefs: (p: Prefs) => void;
  setAutoLockMinutes: (m: number | null) => void;
}

export const DEFAULT_PREFS: Prefs = { theme: "system", language: null, sidebarCollapsed: false };

export const useAppStore = create<AppStore>((set) => ({
  phase: "loading",
  lastLockReason: null,
  prefs: DEFAULT_PREFS,
  autoLockMinutes: null,
  setPhase: (phase) => set({ phase }),
  // Going to the lock screen unmounts every page, so no sensitive state
  // survives in components.
  locked: (reason) => set({ phase: "locked", lastLockReason: reason, autoLockMinutes: null }),
  setPrefs: (prefs) => set({ prefs }),
  setAutoLockMinutes: (autoLockMinutes) => set({ autoLockMinutes }),
}));
