import { describe, expect, it } from "vitest";

import type { Sample } from "@/shared/ipc/bindings/Sample";

import { CPU_WINDOW_MS, applyEvent, isStale, type MonitorEntry } from "./monitorStore";

const empty: MonitorEntry = { last: null, cpu: [], failedAt: null, failCode: null, ended: false };

function sample(t: number, cpu: number | null): Sample {
  const unavailable = { state: "unavailable", reason: { kind: "unsupported_server" } } as const;
  return {
    takenAt: t,
    cpu: cpu === null ? { state: "pending" } : { state: "available", value: { usagePercent: cpu, cores: 2 }, source: "proc_stat" },
    memory: unavailable,
    disks: unavailable,
    uptimeSeconds: unavailable,
    load: unavailable,
    system: unavailable,
  };
}

describe("monitor store", () => {
  it("keeps five minutes of CPU and never charts pending readings", () => {
    let e = applyEvent(empty, { type: "sample", sample: sample(1000, null) });
    expect(e.cpu).toEqual([]);
    e = applyEvent(e, { type: "sample", sample: sample(2000, 40) });
    e = applyEvent(e, { type: "sample", sample: sample(2000 + CPU_WINDOW_MS + 1, 60) });
    expect(e.cpu.map((p) => p.v)).toEqual([60]);
  });

  it("marks old samples, failed probes and ended sessions as stale", () => {
    const e = applyEvent(empty, { type: "sample", sample: sample(10_000, 5) });
    expect(isStale(e, 10_000 + 14_000, 5000)).toBe(false);
    expect(isStale(e, 10_000 + 16_000, 5000)).toBe(true);
    const failed = applyEvent(e, { type: "probe_failed", code: "SSH_TIMEOUT", at: 11_000 });
    expect(isStale(failed, 11_000, 5000)).toBe(true);
    expect(failed.last).toBe(e.last);
    // A new sample clears the failure.
    expect(applyEvent(failed, { type: "sample", sample: sample(12_000, 7) }).failedAt).toBeNull();
    expect(isStale(applyEvent(e, { type: "ended" }), 10_000, 5000)).toBe(true);
  });
});
