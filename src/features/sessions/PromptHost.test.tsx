import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { loadLanguage } from "@/i18n";

type Handler = (p: unknown) => void;
const handlers: Record<string, Handler> = {};
const answerHostKey = vi.fn(async () => undefined);
const answerCredential = vi.fn(async () => undefined);
vi.mock("@/shared/ipc/client", () => ({
  api: {
    onPrompt: (h: Handler) => ((handlers.prompt = h), Promise.resolve(() => undefined)),
    onPromptClosed: (h: Handler) => ((handlers.closed = h), Promise.resolve(() => undefined)),
    promptAnswerHostKey: (...a: unknown[]) => answerHostKey(...(a as [])),
    promptAnswerCredential: (...a: unknown[]) => answerCredential(...(a as [])),
  },
}));

import { PromptHost } from "./PromptHost";

const hostKeyEvent = {
  id: "p1",
  attemptId: "s1",
  connectionName: "web-01",
  groupSensitive: false,
  prompt: { kind: "hostKey", hopLabel: "web-01", host: "10.0.0.5", port: 2222, keyType: "ssh-ed25519", fingerprint: "SHA256:abc", otherTypesKnown: false },
};

describe("PromptHost", () => {
  beforeEach(async () => {
    answerHostKey.mockClear();
    answerCredential.mockClear();
    await loadLanguage("es");
    await i18n.changeLanguage("es");
  });

  it("unknown host: Reject has focus, shows the fingerprint and sends the decision", async () => {
    render(<PromptHost />);
    await act(async () => handlers.prompt!(hostKeyEvent));
    expect(screen.getByText("Servidor desconocido")).toBeInTheDocument();
    expect(screen.getByText("SHA256:abc")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Rechazar" })).toHaveFocus();
    await userEvent.click(screen.getByRole("checkbox"));
    await userEvent.click(screen.getByRole("button", { name: "Aceptar y recordar" }));
    expect(answerHostKey).toHaveBeenCalledWith("p1", { decision: "acceptAndSave", alsoUserFile: true });
    expect(screen.queryByText("Servidor desconocido")).not.toBeInTheDocument();
  });

  it("Escape does not dismiss a security prompt", async () => {
    render(<PromptHost />);
    await act(async () => handlers.prompt!(hostKeyEvent));
    await userEvent.keyboard("{Escape}");
    expect(screen.getByText("Servidor desconocido")).toBeInTheDocument();
    expect(answerHostKey).not.toHaveBeenCalled();
  });

  it("password prompt: masked field, cancel sends null", async () => {
    render(<PromptHost />);
    await act(async () =>
      handlers.prompt!({ ...hostKeyEvent, id: "p2", groupSensitive: true, prompt: { kind: "password", hopLabel: "web-01", user: "alice", host: "10.0.0.5", retry: true } }),
    );
    expect(screen.getByText("Contraseña de alice@10.0.0.5")).toBeInTheDocument();
    const field = screen.getByLabelText("Contraseña");
    expect(field).toHaveAttribute("type", "password");
    expect(screen.getByText("Grupo sensible")).toBeInTheDocument();
    expect(screen.getByText(/no ha funcionado/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    expect(answerCredential).toHaveBeenCalledWith("p2", null);
  });

  it("an expired prompt closes", async () => {
    render(<PromptHost />);
    await act(async () => handlers.prompt!(hostKeyEvent));
    await act(async () => handlers.closed!({ id: "p1" }));
    expect(screen.queryByText("Servidor desconocido")).not.toBeInTheDocument();
  });
});
