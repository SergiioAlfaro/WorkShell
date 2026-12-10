import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";

import { useSettings } from "@/app/settingsStore";

/** Current permission; asks the system first when `ask` is set. */
export async function notificationPermission(ask: boolean): Promise<string> {
  try {
    if (await isPermissionGranted()) return "granted";
    return ask ? await requestPermission() : "default";
  } catch {
    return "unavailable";
  }
}

/**
 * A desktop notification (RF-CFG-07), only when the window does not have
 * the focus: while the user is looking at the application the in-app toast
 * is enough. Never includes secrets: only server names and file counts.
 */
export async function notifyAway(kind: "transfers" | "disconnects", title: string, body: string): Promise<boolean> {
  const s = useSettings.getState().settings;
  if (!s || (kind === "transfers" ? !s.notifyTransfers : !s.notifyDisconnects)) return false;
  if (document.hasFocus()) return false;
  if ((await notificationPermission(false)) !== "granted") return false;
  sendNotification({ title, body });
  return true;
}
