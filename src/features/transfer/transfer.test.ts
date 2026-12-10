import { describe, expect, it } from "vitest";

import type { TransferInfo } from "@/shared/ipc/bindings/TransferInfo";
import { formatBytes, formatDuration } from "@/shared/format";

import { useTransfers } from "./transferStore";

const info = (id: string, state: TransferInfo["state"]): TransferInfo => ({
  id,
  sessionId: "s",
  connectionId: "c",
  label: "srv",
  direction: "upload",
  protocol: "sftp",
  names: ["a"],
  sourceDir: "/",
  destination: "/",
  state,
  conflict: null,
  totalBytes: 0,
  doneBytes: 0,
  totalFiles: 0,
  doneFiles: 0,
  current: null,
  speed: null,
  etaMs: null,
  createdAt: 0,
  finishedAt: null,
  counts: { done: 0, skipped: 0, excluded: 0, failed: 0, cancelled: 0 },
  error: null,
  retryOf: null,
  attempt: 1,
  maxAttempts: 4,
  nextRetryAt: null,
  bulkId: null,
  conflictPolicy: "ask",
  protocolFixed: false,
  createDestination: false,
});

describe("formatting", () => {
  it("formats sizes and durations", () => {
    expect(formatBytes(0, "en")).toBe("0 B");
    expect(formatBytes(1536, "en")).toBe("1.5 KB");
    expect(formatBytes(2 * 1024 ** 3, "es")).toBe("2 GB");
    expect(formatBytes(150 * 1024 ** 2, "en")).toBe("150 MB");
    expect(formatDuration(65_000)).toBe("1:05");
    expect(formatDuration(3_725_000)).toBe("1:02:05");
  });
});

describe("transfer queue store", () => {
  it("updates in place and removes only finished transfers", () => {
    const st = useTransfers.getState();
    st.clear();
    st.apply(info("1", "running"));
    st.apply(info("2", "completed"));
    st.apply(info("3", "failed"));
    st.apply({ ...info("1", "running"), doneBytes: 10 });
    expect(useTransfers.getState().transfers.map((t) => t.id)).toEqual(["1", "2", "3"]);
    expect(useTransfers.getState().transfers[0]!.doneBytes).toBe(10);
    st.remove("3");
    expect(useTransfers.getState().transfers.map((t) => t.id)).toEqual(["1", "2"]);
    st.remove("1");
    expect(useTransfers.getState().transfers.map((t) => t.id)).toEqual(["1", "2"]);
    st.remove(null);
    expect(useTransfers.getState().transfers.map((t) => t.id)).toEqual(["1"]);
  });
});
