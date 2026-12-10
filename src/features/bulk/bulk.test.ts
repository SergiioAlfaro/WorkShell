import { beforeEach, describe, expect, it } from "vitest";

import type { BulkItem } from "@/shared/ipc/bindings/BulkItem";
import type { BulkRun } from "@/shared/ipc/bindings/BulkRun";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import type { TransferInfo } from "@/shared/ipc/bindings/TransferInfo";

import {
  appendOutput,
  checkCommand,
  counts,
  downloadFolders,
  EMPTY_SELECTION,
  groupState,
  isRunFinished,
  itemState,
  pathLines,
  resolveSelection,
  RULE_CASES,
  safeFolderName,
  toggleGroup,
  toggleServer,
  UNGROUPED,
} from "./bulk";
import { useBulk } from "./bulkStore";

const conn = (id: string, groupId: string | null, name = id, username = "alice"): Connection => ({
  id,
  name,
  host: `${id}.example`,
  port: 22,
  username,
  description: "",
  groupId,
  authMethods: ["agent"],
  keyPath: null,
  hasPassword: false,
  hasPassphrase: false,
  jumpConnectionId: null,
  portKnocking: null,
  transferProtocol: "sftp",
  options: { connectTimeoutSecs: 15, keepaliveSecs: 10, compression: false, legacyAlgorithms: false },
  isFavorite: false,
  importSource: null,
  lastConnectedAt: null,
  createdAt: 0,
  updatedAt: 0,
});

const all = [conn("w1", "web"), conn("w2", "web"), conn("d1", "db"), conn("x", null)];

describe("command rules (shared with the backend)", () => {
  it("agrees with every case of command-rules.json", () => {
    expect(RULE_CASES.length).toBeGreaterThanOrEqual(10);
    for (const c of RULE_CASES) {
      expect(checkCommand(c.command), c.command).toEqual({ destructive: c.destructive, privileged: c.privileged, secret: c.secret });
    }
  });
});

describe("selection", () => {
  it("combines whole groups, single servers and exclusions", () => {
    let s = toggleGroup(EMPTY_SELECTION, "web", all);
    expect(resolveSelection(s, all).map((c) => c.id)).toEqual(["w1", "w2"]);
    expect(groupState(s, "web", all)).toBe("all");
    // Leaving one out of the group.
    s = toggleServer(s, all[1]!);
    expect(resolveSelection(s, all).map((c) => c.id)).toEqual(["w1"]);
    expect(groupState(s, "web", all)).toBe("some");
    // Mixed: plus a server of another group and one without group.
    s = toggleServer(s, all[2]!);
    s = toggleGroup(s, UNGROUPED, all);
    expect(resolveSelection(s, all).map((c) => c.id)).toEqual(["w1", "d1", "x"]);
    // Ticking the group again selects it whole (exclusions reset).
    s = toggleGroup(s, "web", all);
    expect(resolveSelection(s, all).map((c) => c.id)).toEqual(["w1", "w2", "d1", "x"]);
    s = toggleGroup(s, "web", all);
    expect(resolveSelection(s, all).map((c) => c.id)).toEqual(["d1", "x"]);
  });

  it("never selects a server twice and keeps the connections' order", () => {
    const s = { groups: ["web"], servers: ["w1", "w1"], excluded: [] };
    expect(resolveSelection(s, all).map((c) => c.id)).toEqual(["w1", "w2"]);
  });
});

const item = (over: Partial<BulkItem> = {}): BulkItem => ({
  connectionId: "c",
  label: "c",
  state: "pending",
  exitCode: null,
  exitSignal: null,
  stdout: "",
  stderr: "",
  stdoutTruncated: false,
  stderrTruncated: false,
  timedOut: false,
  error: null,
  startedAt: null,
  finishedAt: null,
  transferIds: [],
  destination: null,
  ...over,
});

const tr = (id: string, state: TransferInfo["state"], sessionId = "s"): TransferInfo =>
  ({ id, state, sessionId, totalBytes: 100, doneBytes: 50, speed: 10 }) as TransferInfo;

describe("states", () => {
  it("derives a server's state from its transfers", () => {
    const i = item({ transferIds: ["a", "b"], state: "running" });
    expect(itemState(i, [tr("a", "queued"), tr("b", "queued")])).toBe("pending");
    expect(itemState(i, [tr("a", "running", ""), tr("b", "queued")])).toBe("connecting");
    expect(itemState(i, [tr("a", "running"), tr("b", "completed")])).toBe("running");
    expect(itemState(i, [tr("a", "completed"), tr("b", "completed")])).toBe("completed");
    expect(itemState(i, [tr("a", "completed"), tr("b", "partial")])).toBe("failed");
    expect(itemState(i, [tr("a", "completed"), tr("b", "cancelled")])).toBe("cancelled");
    // A transfer not known yet: the backend state.
    expect(itemState(i, [tr("a", "completed")])).toBe("running");
  });

  it("counts every state and never reports a global success", () => {
    const run = {
      kind: "command",
      finishedAt: 1,
      items: [item({ state: "completed" }), item({ state: "failed" }), item({ state: "cancelled" })],
    } as BulkRun;
    expect(counts(run, [])).toEqual({ pending: 0, connecting: 0, running: 0, completed: 1, failed: 1, cancelled: 1 });
    expect(isRunFinished(run, [])).toBe(true);
    expect(isRunFinished({ ...run, finishedAt: null }, [])).toBe(false);
  });
});

describe("download folders", () => {
  it("uses safe, unique names like the backend", () => {
    expect(safeFolderName("web 01")).toBe("web_01");
    expect(safeFolderName("../etc")).toBe("etc");
    expect(safeFolderName("a/b\\c")).toBe("a_b_c");
    expect(safeFolderName("...")).toBe("server");
    expect(safeFolderName("Producción")).toBe("Producción");
    const servers = [conn("1", null, "web"), conn("2", null, "Web"), conn("3", null, "db"), conn("4", null, "web")];
    expect(downloadFolders("/tmp/dl/", servers)).toEqual(["/tmp/dl/web", "/tmp/dl/Web-2", "/tmp/dl/db", "/tmp/dl/web-3"]);
  });
});

describe("paths and output", () => {
  it("reads one path per line", () => {
    expect(pathLines(" /a \n\n/b\n/a\n")).toEqual(["/a", "/b"]);
  });

  it("appends live output without duplicating a snapshot", () => {
    expect(appendOutput("abc", 3, "de")).toBe("abcde");
    expect(appendOutput("abcde", 3, "de")).toBeNull();
    expect(appendOutput("abcd", 3, "de")).toBe("abcde");
    expect(appendOutput("ab", 3, "de")).toBeNull();
  });
});

describe("store", () => {
  beforeEach(() => useBulk.getState().clear());

  it("applies runs and output chunks, and prepares a retry to confirm", () => {
    const run = { id: "r", kind: "command", command: "uptime", createdAt: 1, finishedAt: 2, items: [item({ connectionId: "a", state: "failed" }), item({ connectionId: "b", state: "completed" })] } as BulkRun;
    useBulk.getState().apply(run);
    useBulk.getState().output({ runId: "r", connectionId: "a", stream: "stderr", offset: 0, data: "boom\n" });
    useBulk.getState().output({ runId: "r", connectionId: "a", stream: "stderr", offset: 0, data: "boom\n" });
    expect(useBulk.getState().runs[0]!.items[0]!.stderr).toBe("boom\n");
    useBulk.getState().prepareRetry(run, ["a"]);
    const st = useBulk.getState();
    expect(st.commandDraft).toBe("uptime");
    expect(st.retryOf).toBe("r");
    expect(st.selection.servers).toEqual(["a"]);
    // Editing the command means it is no longer a plain retry.
    st.setCommandDraft("uptime -p");
    expect(useBulk.getState().retryOf).toBeNull();
  });
});
