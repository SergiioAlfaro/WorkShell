/**
 * The only module that talks to the backend. Every call is typed with the
 * bindings generated from Rust (ADR-14). Components never call `invoke`.
 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { ActivityEvent } from "./bindings/ActivityEvent";
import type { AppError } from "./bindings/AppError";
import type { AppInfo } from "./bindings/AppInfo";
import type { AppSettings } from "./bindings/AppSettings";
import type { DashboardSummary } from "./bindings/DashboardSummary";
import type { LockedEvent } from "./bindings/LockedEvent";
import type { Prefs } from "./bindings/Prefs";
import type { VaultStatus } from "./bindings/VaultStatus";
import type { AgentStatus } from "./bindings/AgentStatus";
import type { Connection } from "./bindings/Connection";
import type { ConnectionInput } from "./bindings/ConnectionInput";
import type { Group } from "./bindings/Group";
import type { GroupInput } from "./bindings/GroupInput";
import type { ImportPreviewView } from "./bindings/ImportPreviewView";
import type { ImportResult } from "./bindings/ImportResult";
import type { KnownHostEntry } from "./bindings/KnownHostEntry";
import type { ProgressEvent } from "./bindings/ProgressEvent";
import type { PromptClosedEvent } from "./bindings/PromptClosedEvent";
import type { PromptEvent } from "./bindings/PromptEvent";
import type { SessionInfo } from "./bindings/SessionInfo";
import type { SessionRecord } from "./bindings/SessionRecord";
import type { ConflictDecision } from "./bindings/ConflictDecision";
import type { Direction } from "./bindings/Direction";
import type { ItemResult } from "./bindings/ItemResult";
import type { Listing } from "./bindings/Listing";
import type { RemoteOpened } from "./bindings/RemoteOpened";
import type { TerminalAttach } from "./bindings/TerminalAttach";
import type { ActivityPage } from "./bindings/ActivityPage";
import type { ActivityQuery } from "./bindings/ActivityQuery";
import type { BackupResult } from "./bindings/BackupResult";
import type { ConnectionsExport } from "./bindings/ConnectionsExport";
import type { DataInfo } from "./bindings/DataInfo";
import type { ClearScope } from "./bindings/ClearScope";
import type { CommandHistory } from "./bindings/CommandHistory";
import type { ExportFormat } from "./bindings/ExportFormat";
import type { ExportResult } from "./bindings/ExportResult";
import type { MonitorEvent } from "./bindings/MonitorEvent";
import type { TransferInfo } from "./bindings/TransferInfo";
import type { TerminalInfo } from "./bindings/TerminalInfo";
import type { TestReport } from "./bindings/TestReport";
import type { KnockTestInput } from "./bindings/KnockTestInput";
import type { KnockTestReport } from "./bindings/KnockTestReport";
import type { BulkCommandCheck } from "./bindings/BulkCommandCheck";
import type { BulkCommandInput } from "./bindings/BulkCommandInput";
import type { BulkDownloadInput } from "./bindings/BulkDownloadInput";
import type { BulkOutputEvent } from "./bindings/BulkOutputEvent";
import type { BulkRun } from "./bindings/BulkRun";
import type { BulkUploadInput } from "./bindings/BulkUploadInput";

export type HostKeyDecision =
  | { decision: "reject" }
  | { decision: "acceptOnce" }
  | { decision: "acceptAndSave"; alsoUserFile: boolean };

export function isAppError(e: unknown): e is AppError {
  return typeof e === "object" && e !== null && "code" in e && "category" in e;
}

/** Normalises anything thrown by `invoke` into an AppError. */
export function toAppError(e: unknown): AppError {
  if (isAppError(e)) return e;
  return { code: "INTERNAL", category: "internal", retryable: false, retryAfterMs: null, details: null };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toAppError(e);
  }
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),

  vaultStatus: () => call<VaultStatus>("vault_status"),
  vaultInitialize: (password: string, confirmation: string) =>
    call<VaultStatus>("vault_initialize", { password, confirmation }),
  vaultUnlock: (password: string) => call<VaultStatus>("vault_unlock", { password }),
  vaultLock: () => call<void>("vault_lock"),
  vaultReset: (confirmation: string) => call<VaultStatus>("vault_reset", { confirmation }),
  vaultChangePassword: (current: string, newPassword: string, confirmation: string) =>
    call<void>("vault_change_password", { current, newPassword, confirmation }),

  prefsGet: () => call<Prefs>("prefs_get"),
  prefsSet: (prefs: Prefs) => call<Prefs>("prefs_set", { prefs }),
  userActivity: () => call<void>("user_activity"),

  settingsGet: () => call<AppSettings>("settings_get"),
  settingsUpdate: (settings: AppSettings) => call<AppSettings>("settings_update", { settings }),
  activityRecent: (limit: number, onlyErrors: boolean) =>
    call<ActivityEvent[]>("activity_recent", { limit, onlyErrors }),
  dashboardSummary: () => call<DashboardSummary>("dashboard_summary"),

  connectionsList: () => call<Connection[]>("connections_list"),
  connectionSave: (id: string | null, input: ConnectionInput) => call<Connection>("connection_save", { id, input }),
  connectionDelete: (id: string, confirmName: string | null) => call<void>("connection_delete", { id, confirmName }),
  connectionDuplicate: (id: string, newName: string) => call<Connection>("connection_duplicate", { id, newName }),
  connectionSetFavorite: (id: string, favorite: boolean) => call<Connection>("connection_set_favorite", { id, favorite }),
  connectionSetGroup: (id: string, groupId: string | null) => call<Connection>("connection_set_group", { id, groupId }),
  connectionHistory: (id: string, limit: number) => call<SessionRecord[]>("connection_history", { id, limit }),
  connectionTest: (id: string, attemptId: string) => call<TestReport>("connection_test", { id, attemptId }),
  groupsList: () => call<Group[]>("groups_list"),
  groupSave: (id: string | null, input: GroupInput) => call<Group>("group_save", { id, input }),
  groupDelete: (id: string) => call<void>("group_delete", { id }),
  sshConfigPreview: () => call<ImportPreviewView>("ssh_config_preview"),
  sshConfigImport: (aliases: string[], groupId: string | null) => call<ImportResult>("ssh_config_import", { aliases, groupId }),
  knownHostsList: () => call<KnownHostEntry[]>("known_hosts_list"),
  knownHostRemove: (line: number, fingerprint: string) => call<void>("known_host_remove", { line, fingerprint }),
  sshAgentStatus: () => call<AgentStatus>("ssh_agent_status"),
  sessionOpen: (connectionId: string, confirmRetry = false) => call<SessionInfo>("session_open", { connectionId, confirmRetry }),
  sessionClose: (id: string) => call<void>("session_close", { id }),
  sessionsList: () => call<SessionInfo[]>("sessions_list"),
  promptAnswerHostKey: (id: string, decision: HostKeyDecision) => call<void>("prompt_answer_host_key", { id, decision }),
  promptAnswerCredential: (id: string, values: string[] | null) => call<void>("prompt_answer_credential", { id, values }),

  terminalOpen: (sessionId: string, cols: number, rows: number, adoptSession: boolean) =>
    call<TerminalInfo>("terminal_open", { sessionId, cols, rows, adoptSession }),
  /** Output arrives on `output` as raw bytes (replay first, then live). */
  terminalAttach: (id: string, output: Channel<ArrayBuffer>) => call<TerminalAttach>("terminal_attach", { id, output }),
  terminalInput: (id: string, data: string, binary: boolean) => call<void>("terminal_input", { id, data, binary }),
  terminalResize: (id: string, cols: number, rows: number) => call<void>("terminal_resize", { id, cols, rows }),
  terminalAck: (id: string, generation: number, bytes: number) => call<void>("terminal_ack", { id, generation, bytes }),
  terminalClose: (id: string) => call<void>("terminal_close", { id }),
  terminalRename: (id: string, title: string | null) => call<TerminalInfo>("terminal_rename", { id, title }),
  terminalsList: () => call<TerminalInfo[]>("terminals_list"),
  clipboardReadText: () => call<string>("clipboard_read_text"),
  clipboardWriteText: (text: string) => call<void>("clipboard_write_text", { text }),
  openExternalUrl: (url: string) => call<void>("open_external_url", { url }),

  localHome: () => call<string>("local_home"),
  localList: (path: string) => call<Listing>("local_list", { path }),
  localMkdir: (parent: string, name: string) => call<string>("local_mkdir", { parent, name }),
  localRename: (path: string, newName: string) => call<string>("local_rename", { path, newName }),
  localDelete: (paths: string[], permanently: boolean) => call<void>("local_delete", { paths, permanently }),
  remoteOpen: (sessionId: string, adoptSession: boolean) => call<RemoteOpened>("remote_open", { sessionId, adoptSession }),
  remoteClose: (sessionId: string) => call<void>("remote_close", { sessionId }),
  remoteList: (sessionId: string, path: string) => call<Listing>("remote_list", { sessionId, path }),
  remoteMkdir: (sessionId: string, parent: string, name: string) => call<string>("remote_mkdir", { sessionId, parent, name }),
  remoteRename: (sessionId: string, path: string, newName: string) => call<string>("remote_rename", { sessionId, path, newName }),
  remoteDelete: (sessionId: string, paths: string[], confirmName: string | null) =>
    call<void>("remote_delete", { sessionId, paths, confirmName }),
  transferStart: (sessionId: string, direction: Direction, sources: string[], destination: string) =>
    call<TransferInfo>("transfer_start", { sessionId, direction, sources, destination }),
  transferResolveConflict: (transferId: string, conflictId: string, decision: ConflictDecision, applyToAll: boolean) =>
    call<void>("transfer_resolve_conflict", { transferId, conflictId, decision, applyToAll }),
  transferCancel: (id: string) => call<void>("transfer_cancel", { id }),
  transferCancelAll: () => call<void>("transfer_cancel_all"),
  transferRetry: (id: string) => call<TransferInfo>("transfer_retry", { id }),
  transferResults: (id: string) => call<ItemResult[]>("transfer_results", { id }),
  transferDismiss: (id: string | null) => call<void>("transfer_dismiss", { id }),
  transfersList: () => call<TransferInfo[]>("transfers_list"),
  monitorStart: (sessionId: string, adoptSession: boolean, events: Channel<MonitorEvent>) =>
    call<void>("monitor_start", { sessionId, adoptSession, events }),
  monitorStop: (sessionId: string) => call<void>("monitor_stop", { sessionId }),
  activityQuery: (query: ActivityQuery) => call<ActivityPage>("activity_query", { query }),
  activityGet: (id: string) => call<ActivityEvent>("activity_get", { id }),
  activityServers: () => call<string[]>("activity_servers"),
  activityClear: (scope: ClearScope) => call<number>("activity_clear", { scope }),
  activityExport: (format: ExportFormat, query: ActivityQuery, includeCommands: boolean) =>
    call<ExportResult | null>("activity_export", { format, query, includeCommands }),
  commandHistory: (server: string | null, text: string) => call<CommandHistory>("command_history", { server, text }),
  commandHistoryClear: () => call<number>("command_history_clear"),
  dataInfo: () => call<DataInfo>("data_info"),
  dataBackup: () => call<BackupResult | null>("data_backup"),
  connectionsExport: () => call<ConnectionsExport | null>("connections_export"),

  knockTest: (testId: string, input: KnockTestInput) => call<KnockTestReport>("knock_test", { testId, input }),
  knockTestCancel: (testId: string) => call<void>("knock_test_cancel", { testId }),
  bulkCommandCheck: (command: string) => call<BulkCommandCheck>("bulk_command_check", { command }),
  bulkCommandStart: (input: BulkCommandInput) => call<BulkRun>("bulk_command_start", { input }),
  bulkUploadStart: (input: BulkUploadInput) => call<BulkRun>("bulk_upload_start", { input }),
  bulkDownloadStart: (input: BulkDownloadInput) => call<BulkRun>("bulk_download_start", { input }),
  bulkCancel: (id: string) => call<void>("bulk_cancel", { id }),
  bulkRetryTransfers: (id: string) => call<BulkRun>("bulk_retry_transfers", { id }),
  bulkRunsList: () => call<BulkRun[]>("bulk_runs_list"),
  bulkRunDismiss: (id: string) => call<void>("bulk_run_dismiss", { id }),

  onTransfer: (h: (e: TransferInfo) => void) => listen<TransferInfo>("sshm://transfer", (ev) => h(ev.payload)),
  onTerminal: (h: (e: TerminalInfo) => void) => listen<TerminalInfo>("sshm://terminal", (ev) => h(ev.payload)),
  onSession: (h: (e: SessionInfo) => void) => listen<SessionInfo>("sshm://session", (ev) => h(ev.payload)),
  onPrompt: (h: (e: PromptEvent) => void) => listen<PromptEvent>("sshm://prompt", (ev) => h(ev.payload)),
  onPromptClosed: (h: (e: PromptClosedEvent) => void) => listen<PromptClosedEvent>("sshm://prompt-closed", (ev) => h(ev.payload)),
  onBulk: (h: (e: BulkRun) => void) => listen<BulkRun>("sshm://bulk", (ev) => h(ev.payload)),
  onBulkOutput: (h: (e: BulkOutputEvent) => void) => listen<BulkOutputEvent>("sshm://bulk-output", (ev) => h(ev.payload)),
  onProgress: (h: (e: ProgressEvent) => void) => listen<ProgressEvent>("sshm://connect-progress", (ev) => h(ev.payload)),

  onLocked: (handler: (e: LockedEvent) => void): Promise<UnlistenFn> =>
    listen<LockedEvent>("sshm://locked", (ev) => handler(ev.payload)),
};

export type Api = typeof api;
