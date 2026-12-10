import { act, render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { loadLanguage } from "@/i18n";

type Handler = (p: unknown) => void;
const handlers: Record<string, Handler> = {};
vi.mock("@/shared/ipc/client", () => ({
  api: {
    onTransfer: (h: Handler) => ((handlers.transfer = h), Promise.resolve(() => undefined)),
    transfersList: () => Promise.resolve([]),
  },
}));
const notify = vi.fn(async () => true);
vi.mock("@/features/settings/notifications", () => ({ notifyAway: (...a: unknown[]) => notify(...(a as [])) }));

import { TransferEvents } from "./TransferEvents";

const base = { id: "t1", label: "web-01 (alice@10.0.0.5)", direction: "download", protocol: "sftp", names: ["payroll-2026.xlsx", "secret-plan.pdf"] };

describe("TransferEvents", () => {
  it("desktop notifications name the server, never the files (SECURITY §9)", async () => {
    await loadLanguage("en");
    render(<TransferEvents />);
    await act(async () => handlers.transfer!({ ...base, state: "running" }));
    await act(async () => handlers.transfer!({ ...base, state: "completed" }));
    expect(notify).toHaveBeenCalledTimes(1);
    const [kind, , body] = notify.mock.calls[0] as unknown as [string, string, string];
    expect(kind).toBe("transfers");
    expect(body).toBe("web-01 (alice@10.0.0.5)");
    expect(JSON.stringify(notify.mock.calls)).not.toMatch(/payroll|secret-plan/);
  });
});
