import { describe, expect, it, vi } from "vitest";

import { INPUT_CHUNK, InputSender, takeChunk } from "./inputSender";
import { useTerminals, type Tab } from "./terminalStore";
import { isAppShortcut } from "./TerminalView";

vi.mock("@/shared/ipc/client", () => ({
  api: { terminalInput: vi.fn(() => Promise.resolve()) },
  toAppError: (e: unknown) => e,
}));

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);

describe("terminal shortcuts", () => {
  it("leaves control keys to the server", () => {
    for (const k of ["c", "d", "z", "l", "k", "n", "b"]) expect(isAppShortcut(key({ key: k, ctrlKey: true }))).toBe(false);
  });
  it("keeps Ctrl+Shift combinations and tab switching for the app", () => {
    for (const k of ["C", "V", "F", "W", "T", "L"]) expect(isAppShortcut(key({ key: k, ctrlKey: true, shiftKey: true }))).toBe(true);
    expect(isAppShortcut(key({ key: "Tab", ctrlKey: true }))).toBe(true);
    expect(isAppShortcut(key({ key: "c", ctrlKey: true, altKey: true }))).toBe(false);
  });
});

describe("input", () => {
  it("never splits a surrogate pair", () => {
    const s = "a".repeat(INPUT_CHUNK - 1) + "🚀" + "b";
    const first = takeChunk(s);
    expect(first.length).toBe(INPUT_CHUNK - 1);
    expect(s.slice(first.length).startsWith("🚀")).toBe(true);
  });

  it("sends in order, one call at a time, merging what is typed meanwhile", async () => {
    const { api } = await import("@/shared/ipc/client");
    const calls: string[] = [];
    let release!: () => void;
    vi.mocked(api.terminalInput).mockImplementation((_id, data) => {
      calls.push(data);
      return calls.length === 1 ? new Promise<void>((r) => (release = r)) : Promise.resolve();
    });
    const s = new InputSender(() => "t1", () => undefined);
    s.send("l", false);
    s.send("s", false);
    s.send("\r", false);
    expect(calls).toEqual(["l"]);
    release();
    await vi.waitFor(() => expect(calls).toEqual(["l", "s\r"]));
  });
});

const tab = (k: string, id: string): Tab => ({
  key: k,
  connectionId: "c",
  label: "srv (u@h:22)",
  terminalId: id,
  sessionId: "s",
  status: "running",
  exitCode: null,
  title: null,
  error: null,
  epoch: 0,
});

describe("terminal tabs", () => {
  it("follows backend events without creating tabs", () => {
    const st = useTerminals.getState();
    st.clear();
    st.add(tab("a", "t1"));
    st.add(tab("b", "t2"));
    st.add(tab("c", "t3"));
    st.setActive("b");
    const info = { id: "t2", sessionId: "s", connectionId: "c", label: "x", title: null, exitCode: 0, exitSignal: null, openedAt: 0, cols: 80, rows: 24 };
    useTerminals.getState().apply({ ...info, state: "exited" });
    expect(useTerminals.getState().tabs[1]!.status).toBe("exited");
    useTerminals.getState().apply({ ...info, id: "unknown", state: "running" });
    expect(useTerminals.getState().tabs).toHaveLength(3);
    useTerminals.getState().apply({ ...info, state: "closed" });
    expect(useTerminals.getState().tabs.map((t) => t.key)).toEqual(["a", "c"]);
    expect(useTerminals.getState().activeKey).toBe("c");
    useTerminals.getState().move("c", 0);
    expect(useTerminals.getState().tabs.map((t) => t.key)).toEqual(["c", "a"]);
  });
});
