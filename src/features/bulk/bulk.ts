/**
 * Pure helpers of «Bulk operations»: command checks (same rules file as the
 * backend), server selection, item states and counts.
 */
import rules from "@/shared/bulk/command-rules.json";
import type { BulkItem } from "@/shared/ipc/bindings/BulkItem";
import type { BulkRun } from "@/shared/ipc/bindings/BulkRun";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { Group } from "@/shared/ipc/bindings/Group";
import type { TransferInfo } from "@/shared/ipc/bindings/TransferInfo";

export const MAX_CONCURRENCY = 16;
export const DEFAULT_CONCURRENCY = 4;
export const DEFAULT_TIMEOUT_SECS = 600;
export const MAX_TIMEOUT_SECS = 24 * 3600;

/** Same normalisation as `src-tauri/src/services/bulk.rs`. */
export function normalize(command: string): string {
  const lowered = command.toLowerCase().replace(/[;|&()`'"\n\r\t]/g, " ");
  return ` ${lowered.split(/\s+/).filter(Boolean).join(" ")} `;
}

export interface CommandCheck {
  destructive: boolean;
  privileged: boolean;
  secret: boolean;
}

export function checkCommand(command: string): CommandCheck {
  const n = normalize(command);
  const any = (list: string[]) => list.some((p) => n.includes(p));
  return { destructive: any(rules.destructive), privileged: any(rules.privileged), secret: any(rules.secret) };
}

export const RULE_CASES = rules.cases;

// ----- selection -------------------------------------------------------------

/** Groups chosen whole, servers chosen one by one, servers left out. */
export interface Selection {
  groups: string[];
  servers: string[];
  excluded: string[];
}

export const EMPTY_SELECTION: Selection = { groups: [], servers: [], excluded: [] };
/** Pseudo-group for servers without a group. */
export const UNGROUPED = "__ungrouped__";

const groupOf = (c: Connection) => c.groupId ?? UNGROUPED;

/** The exact servers a run would use, in the connections' order. */
export function resolveSelection(sel: Selection, connections: Connection[]): Connection[] {
  const groups = new Set(sel.groups);
  const servers = new Set(sel.servers);
  const excluded = new Set(sel.excluded);
  return connections.filter((c) => (groups.has(groupOf(c)) || servers.has(c.id)) && !excluded.has(c.id));
}

export function isSelected(sel: Selection, c: Connection): boolean {
  return (sel.groups.includes(groupOf(c)) || sel.servers.includes(c.id)) && !sel.excluded.includes(c.id);
}

/** Ticks or unticks one server, whether it came from a group or not. */
export function toggleServer(sel: Selection, c: Connection): Selection {
  const without = (l: string[]) => l.filter((x) => x !== c.id);
  if (isSelected(sel, c)) {
    return sel.groups.includes(groupOf(c))
      ? { ...sel, servers: without(sel.servers), excluded: [...without(sel.excluded), c.id] }
      : { ...sel, servers: without(sel.servers) };
  }
  return sel.groups.includes(groupOf(c))
    ? { ...sel, excluded: without(sel.excluded) }
    : { ...sel, servers: [...without(sel.servers), c.id], excluded: without(sel.excluded) };
}

/** Whole group: all its servers in, or all out (exclusions reset). */
export function toggleGroup(sel: Selection, groupId: string, connections: Connection[]): Selection {
  const members = new Set(connections.filter((c) => groupOf(c) === groupId).map((c) => c.id));
  const clean = {
    servers: sel.servers.filter((x) => !members.has(x)),
    excluded: sel.excluded.filter((x) => !members.has(x)),
  };
  return groupState(sel, groupId, connections) === "all"
    ? { groups: sel.groups.filter((g) => g !== groupId), ...clean }
    : { groups: [...sel.groups.filter((g) => g !== groupId), groupId], ...clean };
}

export function groupState(sel: Selection, groupId: string, connections: Connection[]): "all" | "some" | "none" {
  const members = connections.filter((c) => groupOf(c) === groupId);
  const n = members.filter((c) => isSelected(sel, c)).length;
  if (n === 0) return "none";
  return n === members.length ? "all" : "some";
}

export interface TargetFlags {
  sensitive: boolean;
  root: boolean;
}

export function targetFlags(c: Connection, groups: Group[]): TargetFlags {
  return {
    sensitive: groups.some((g) => g.id === c.groupId && g.isSensitive),
    root: c.username === "root",
  };
}

export const label = (c: Connection) => `${c.name} (${c.username}@${c.host}:${c.port})`;

// ----- states ----------------------------------------------------------------

export type ItemState = BulkItem["state"];
export const STATES: ItemState[] = ["pending", "connecting", "running", "completed", "failed", "cancelled"];

/** Live state of a server: for transfers, from its queue transfers. */
export function itemState(item: BulkItem, transfers: TransferInfo[]): ItemState {
  if (item.transferIds.length === 0) return item.state;
  const own = item.transferIds.map((id) => transfers.find((t) => t.id === id));
  if (own.some((t) => !t)) return item.state;
  const list = own as TransferInfo[];
  if (list.some((t) => t.state === "running" && t.sessionId === "")) return "connecting";
  if (list.some((t) => ["running", "waiting_conflict", "retrying"].includes(t.state))) return "running";
  if (list.some((t) => t.state === "queued")) return list.every((t) => t.state === "queued") ? "pending" : "running";
  if (list.every((t) => t.state === "completed")) return "completed";
  if (list.some((t) => ["failed", "partial", "interrupted"].includes(t.state))) return "failed";
  return "cancelled";
}

export function counts(run: BulkRun, transfers: TransferInfo[]): Record<ItemState, number> {
  const out = Object.fromEntries(STATES.map((s) => [s, 0])) as Record<ItemState, number>;
  for (const i of run.items) out[itemState(i, transfers)] += 1;
  return out;
}

export function isRunFinished(run: BulkRun, transfers: TransferInfo[]): boolean {
  if (run.kind === "command") return run.finishedAt !== null;
  const c = counts(run, transfers);
  return c.pending + c.connecting + c.running === 0;
}

/** Progress of a server's transfers (bytes and speed summed). */
export function transferProgress(item: BulkItem, transfers: TransferInfo[]) {
  const own = transfers.filter((t) => item.transferIds.includes(t.id));
  const total = own.reduce((a, t) => a + t.totalBytes, 0);
  const done = own.reduce((a, t) => a + t.doneBytes, 0);
  const speed = own.reduce((a, t) => a + (t.speed ?? 0), 0);
  return { total, done, speed, percent: total > 0 ? Math.min(100, Math.round((done / total) * 100)) : null };
}

/** Same as `safe_folder_name` in the backend. */
export function safeFolderName(name: string): string {
  let s = [...name].map((c) => (/[\p{L}\p{N}]/u.test(c) || "-_.".includes(c) ? c : "_")).join("");
  s = s.replace(/^[._]+|[._]+$/g, "");
  if (!s) s = "server";
  return [...s].slice(0, 80).join("");
}

/** Local folder of each server for a download (unique, case-insensitive). */
export function downloadFolders(base: string, servers: Connection[]): string[] {
  const used = new Set<string>();
  const root = base.replace(/\/+$/, "") || "/";
  return servers.map((c) => {
    const name = safeFolderName(c.name);
    let candidate = name;
    for (let n = 2; used.has(candidate.toLowerCase()); n++) candidate = `${name}-${n}`;
    used.add(candidate.toLowerCase());
    return `${root === "/" ? "" : root}/${candidate}`;
  });
}

/** One path per line, trimmed, without blanks or duplicates. */
export function pathLines(text: string): string[] {
  return [...new Set(text.split("\n").map((l) => l.trim()).filter(Boolean))];
}

/** Appends live output, skipping text a run snapshot already brought. */
export function appendOutput(current: string, offset: number, data: string): string | null {
  if (offset === current.length) return current + data;
  if (offset < current.length && offset + data.length > current.length) return current + data.slice(current.length - offset);
  return null;
}
