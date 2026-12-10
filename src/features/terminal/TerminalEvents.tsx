import { useEffect } from "react";

import { api } from "@/shared/ipc/client";

import { useTerminals } from "./terminalStore";

/** Restores the tabs after unlocking and keeps them in sync with the backend. */
export function TerminalEvents() {
  useEffect(() => {
    const sub = api.onTerminal((info) => useTerminals.getState().apply(info));
    // After unlocking, the shells are still running: rebuild their tabs.
    if (useTerminals.getState().tabs.length === 0) {
      api.terminalsList().then((list) => useTerminals.getState().load(list), () => undefined);
    }
    return () => void sub.then((u) => u());
  }, []);
  return null;
}
