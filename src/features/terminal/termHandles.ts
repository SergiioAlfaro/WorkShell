import type { SearchAddon } from "@xterm/addon-search";
import type { Terminal } from "@xterm/xterm";

/** What the workspace (menu, shortcuts) can do with a terminal. */
export interface TermHandle {
  term: Terminal;
  search: SearchAddon;
  copy: () => Promise<void>;
  paste: () => Promise<void>;
  focus: () => void;
}

/** Kept apart from TerminalView so that xterm.js loads only with a terminal. */
export const handles = new Map<string, TermHandle>();
