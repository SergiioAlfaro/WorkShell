import { useData } from "@/app/dataStore";
import type { SessionInfo } from "@/shared/ipc/bindings/SessionInfo";
import { api, toAppError } from "@/shared/ipc/client";

import { confirmAuthRetry } from "./authRetry";

/**
 * Opens a session. After three failed logins to the server in five minutes the
 * backend asks for confirmation first (SECURITY §4); declining cancels.
 */
export async function openSession(connectionId: string): Promise<SessionInfo> {
  try {
    return await api.sessionOpen(connectionId);
  } catch (e) {
    const err = toAppError(e);
    if (err.code !== "AUTH_RETRY_CONFIRM") throw err;
    const details = (err.details ?? {}) as { failures?: number; minutes?: number };
    const c = useData.getState().connections.find((x) => x.id === connectionId);
    const ok = await confirmAuthRetry(c?.name ?? connectionId, details.failures ?? 3, details.minutes ?? 5);
    if (!ok) throw { ...err, code: "AUTH_CANCELLED" };
    return api.sessionOpen(connectionId, true);
  }
}

/**
 * A connected session for the connection: reuses one if it exists,
 * otherwise opens one (prompts appear as usual). `adopt` tells the caller
 * the session was opened for it, so the backend closes it with its last user.
 */
export async function ensureSession(connectionId: string): Promise<{ sessionId: string; adopt: boolean }> {
  const live = Object.values(useData.getState().sessions).find((s) => s.connectionId === connectionId && s.state === "connected");
  if (live) return { sessionId: live.id, adopt: false };
  let resolve!: (s: SessionInfo) => void;
  const done = new Promise<SessionInfo>((r) => (resolve = r));
  let wanted: string | null = null;
  const early: SessionInfo[] = [];
  // Listen before opening so the result cannot be missed.
  const unlisten = await api.onSession((s) => {
    if (s.state === "connecting") return;
    if (wanted === null) early.push(s);
    else if (s.id === wanted) resolve(s);
  });
  try {
    const opened = await openSession(connectionId);
    wanted = opened.id;
    const already = early.find((s) => s.id === wanted);
    if (already) resolve(already);
    const result = await done;
    if (result.state !== "connected") throw result.error ?? toAppError(null);
    return { sessionId: result.id, adopt: true };
  } finally {
    unlisten();
  }
}
