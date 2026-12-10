import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { useData } from "@/app/dataStore";
import i18n, { loadLanguage } from "@/i18n";
import type { Connection } from "@/shared/ipc/bindings/Connection";

const del = vi.fn(async () => undefined);
vi.mock("@/shared/ipc/client", () => ({ api: { connectionDelete: (...a: unknown[]) => del(...(a as [])) } }));

import { DeleteDialog } from "./dialogs";

const conn: Connection = {
  id: "c1", name: "db-prod", host: "10.0.0.9", port: 22, username: "root", description: "", groupId: "g1",
  authMethods: ["agent"], keyPath: null, hasPassword: false, hasPassphrase: false, jumpConnectionId: null,
  portKnocking: null,
  transferProtocol: "sftp", options: { connectTimeoutSecs: 15, keepaliveSecs: 10, compression: false, legacyAlgorithms: false },
  isFavorite: false, importSource: null, lastConnectedAt: null, createdAt: 0, updatedAt: 0,
};

describe("DeleteDialog", () => {
  beforeEach(async () => {
    del.mockClear();
    await loadLanguage("es");
    await i18n.changeLanguage("es");
  });

  it("sensitive group: delete stays disabled until the exact name is typed", async () => {
    useData.setState({ groups: [{ id: "g1", name: "Producción", description: "", color: "red", isSensitive: true, sortOrder: 1, connectionCount: 1 }] });
    const onDeleted = vi.fn();
    render(<DeleteDialog connection={conn} onClose={() => undefined} onDeleted={onDeleted} />);
    const button = screen.getByRole("button", { name: "Eliminar" });
    expect(screen.getByRole("button", { name: "Cancelar" })).toHaveFocus();
    expect(button).toBeDisabled();
    await userEvent.type(screen.getByLabelText("db-prod"), "DB-PROD");
    expect(button).toBeDisabled();
    await userEvent.clear(screen.getByLabelText("db-prod"));
    await userEvent.type(screen.getByLabelText("db-prod"), "db-prod");
    await userEvent.click(button);
    expect(del).toHaveBeenCalledWith("c1", "db-prod");
    expect(onDeleted).toHaveBeenCalled();
  });

  it("normal group: no name required", async () => {
    useData.setState({ groups: [] });
    render(<DeleteDialog connection={{ ...conn, groupId: null }} onClose={() => undefined} onDeleted={() => undefined} />);
    await userEvent.click(screen.getByRole("button", { name: "Eliminar" }));
    expect(del).toHaveBeenCalledWith("c1", null);
  });
});
