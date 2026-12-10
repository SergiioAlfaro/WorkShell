import { useEffect } from "react";

import { api } from "@/shared/ipc/client";

const PING_EVERY_MS = 15_000;
const EVENTS = ["pointerdown", "pointermove", "keydown", "wheel"] as const;

/**
 * Tells the backend that the user is active (throttled). The backend owns
 * the inactivity timer and decides when to lock.
 */
export function useActivityPing(enabled: boolean) {
  useEffect(() => {
    if (!enabled) return;
    let last = 0;
    const onActivity = () => {
      const now = Date.now();
      if (now - last < PING_EVERY_MS) return;
      last = now;
      void api.userActivity().catch(() => undefined);
    };
    EVENTS.forEach((e) => window.addEventListener(e, onActivity, { passive: true }));
    return () => EVENTS.forEach((e) => window.removeEventListener(e, onActivity));
  }, [enabled]);
}
