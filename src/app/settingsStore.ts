import { create } from "zustand";

import type { AppSettings } from "@/shared/ipc/bindings/AppSettings";
import { api } from "@/shared/ipc/client";

import { useAppStore } from "./store";

/**
 * The settings kept in the encrypted database, loaded once unlocked so every
 * part of the interface (terminals, notifications, Dashboard) reads the same
 * values. Cleared on lock.
 */
interface SettingsStore {
  settings: AppSettings | null;
  load: () => Promise<AppSettings>;
  save: (patch: Partial<AppSettings>) => Promise<AppSettings>;
  clear: () => void;
}

export const useSettings = create<SettingsStore>((set, get) => ({
  settings: null,
  load: async () => {
    const s = await api.settingsGet();
    set({ settings: s });
    useAppStore.getState().setAutoLockMinutes(s.autoLockMinutes);
    return s;
  },
  save: async (patch) => {
    const current = get().settings ?? (await get().load());
    const saved = await api.settingsUpdate({ ...current, ...patch });
    set({ settings: saved });
    useAppStore.getState().setAutoLockMinutes(saved.autoLockMinutes);
    return saved;
  },
  clear: () => set({ settings: null }),
}));
