import { create } from "zustand";

export interface PasteRequest {
  text: string;
  /** Destination shown in the confirmation (RF-TERM-04). */
  label: string;
  connectionId: string;
  onConfirm: () => void;
}

export interface MenuRequest {
  tabKey: string;
  x: number;
  y: number;
}

/** Dialogs and menus shared by all terminals (one of each at a time). */
interface TermUi {
  paste: PasteRequest | null;
  link: string | null;
  menu: MenuRequest | null;
  searchOpen: boolean;
  requestPaste: (p: PasteRequest) => void;
  requestLink: (uri: string) => void;
  openMenu: (m: MenuRequest) => void;
  setSearchOpen: (open: boolean) => void;
  closeAll: () => void;
}

export const useTermUi = create<TermUi>((set) => ({
  paste: null,
  link: null,
  menu: null,
  searchOpen: false,
  requestPaste: (paste) => set({ paste, menu: null }),
  requestLink: (link) => set({ link, menu: null }),
  openMenu: (menu) => set({ menu }),
  setSearchOpen: (searchOpen) => set({ searchOpen }),
  closeAll: () => set({ paste: null, link: null, menu: null, searchOpen: false }),
}));
