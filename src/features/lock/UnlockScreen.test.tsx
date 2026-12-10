import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useAppStore } from "@/app/store";
import i18n, { loadLanguage } from "@/i18n";

const vaultUnlock = vi.fn();
vi.mock("@/shared/ipc/client", () => ({
  api: { vaultUnlock: (...a: unknown[]) => vaultUnlock(...a), prefsSet: vi.fn(async (p: unknown) => p), vaultReset: vi.fn() },
}));

import { UnlockScreen } from "./UnlockScreen";

describe("UnlockScreen", () => {
  beforeEach(async () => {
    vaultUnlock.mockReset();
    useAppStore.setState({ phase: "locked", lastLockReason: null });
    await loadLanguage("es");
    await i18n.changeLanguage("es");
  });

  it("shows a translated generic error and clears the field on a wrong password", async () => {
    vaultUnlock.mockRejectedValue({ code: "VAULT_WRONG_PASSWORD", category: "security", retryable: false, retryAfterMs: null, details: null });
    render(<UnlockScreen />);
    const input = screen.getByLabelText("Contraseña maestra");
    await userEvent.type(input, "not-the-password");
    await userEvent.click(screen.getByRole("button", { name: "Desbloquear" }));
    expect(await screen.findByText("Contraseña maestra incorrecta.")).toBeInTheDocument();
    expect(input).toHaveValue("");
    expect(useAppStore.getState().phase).toBe("locked");
  });

  it("disables the form while throttled", async () => {
    vaultUnlock.mockRejectedValue({ code: "VAULT_THROTTLED", category: "security", retryable: true, retryAfterMs: 4000, details: null });
    render(<UnlockScreen />);
    await userEvent.type(screen.getByLabelText("Contraseña maestra"), "x");
    await userEvent.click(screen.getByRole("button", { name: "Desbloquear" }));
    expect(await screen.findByText(/Demasiados intentos/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Desbloquear" })).toBeDisabled();
  });

  it("moves to the unlocked phase on success", async () => {
    vaultUnlock.mockResolvedValue({ state: "unlocked", retryAfterMs: null });
    render(<UnlockScreen />);
    await userEvent.type(screen.getByLabelText("Contraseña maestra"), "right");
    await userEvent.click(screen.getByRole("button", { name: "Desbloquear" }));
    await waitFor(() => expect(useAppStore.getState().phase).toBe("unlocked"));
  });

  it("password field is never revealable", () => {
    render(<UnlockScreen />);
    expect(screen.getByLabelText("Contraseña maestra")).toHaveAttribute("type", "password");
  });
});
