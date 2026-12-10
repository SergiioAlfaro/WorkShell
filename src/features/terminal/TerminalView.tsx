import "@xterm/xterm/css/xterm.css";

import { Channel } from "@tauri-apps/api/core";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal } from "@xterm/xterm";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { useAppStore } from "@/app/store";
import { api } from "@/shared/ipc/client";
import { toast } from "@/shared/ui/toast";

import { InputSender } from "./inputSender";
import { type TermHandle, handles } from "./termHandles";
import { type Tab, useTerminals } from "./terminalStore";
import { useTermUi } from "./termUi";
import { FONT_FAMILIES, terminalTheme } from "./xtermTheme";
import { useSettings } from "@/app/settingsStore";



/**
 * Shortcuts that belong to the application even while the terminal has the
 * focus (UI_UX §5). Everything else, including Ctrl+C/D/Z/L, goes to the
 * server.
 */
export function isAppShortcut(e: KeyboardEvent): boolean {
  if (!e.ctrlKey || e.altKey || e.metaKey) return false;
  if (e.key === "Tab" || e.key === "PageUp" || e.key === "PageDown") return true;
  return e.shiftKey && ["c", "v", "f", "w", "t", "l"].includes(e.key.toLowerCase());
}

const toBytes = (m: unknown): Uint8Array =>
  m instanceof ArrayBuffer ? new Uint8Array(m) : m instanceof Uint8Array ? m : new Uint8Array(m as number[]);

export function TerminalView({ tab, active }: { tab: Tab; active: boolean }) {
  const { t } = useTranslation("terminal");
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const idRef = useRef<string | null>(tab.terminalId);
  const statusRef = useRef(tab.status);
  const sender = useRef<InputSender | null>(null);
  const theme = useAppStore((s) => s.prefs.theme);
  const separator = useRef("");
  useEffect(() => {
    separator.current = t("reconnected");
  }, [t]);

  useEffect(() => {
    idRef.current = tab.terminalId;
    statusRef.current = tab.status;
  }, [tab.terminalId, tab.status]);

  // Create the terminal once per tab.
  useEffect(() => {
    const host = hostRef.current!;
    const prefs = useSettings.getState().settings;
    const term = new Terminal({
      fontFamily: FONT_FAMILIES[prefs?.terminalFont ?? "jetbrains_mono"],
      fontSize: prefs?.terminalFontSize ?? 14,
      lineHeight: 1, // box-drawing characters join up (mc, tmux)
      scrollback: prefs?.terminalScrollback ?? 5000,
      cursorStyle: prefs?.terminalCursor ?? "block",
      cursorBlink: prefs?.terminalCursorBlink ?? true,
      allowProposedApi: true, // unicode11
      theme: terminalTheme(prefs?.terminalTheme),
      rightClickSelectsWord: false,
      // WCAG 1.4.3: xterm darkens or lightens any server colour that would be
      // below 4.5:1 on the background (pale yellow on white, dark blue on black).
      minimumContrastRatio: 4.5,
      // Deliberately no clipboard addon: OSC 52 cannot touch the clipboard.
    });
    termRef.current = term;
    const fit = new FitAddon();
    const search = new SearchAddon();
    const unicode = new Unicode11Addon();
    term.loadAddon(fit);
    term.loadAddon(search);
    term.loadAddon(unicode);
    term.unicode.activeVersion = "11";
    term.loadAddon(new WebLinksAddon((ev, uri) => {
      ev.preventDefault();
      useTermUi.getState().requestLink(uri);
    }));

    const s = new InputSender(
      () => (statusRef.current === "running" ? idRef.current : null),
      () => toast({ tone: "warning", title: t("toast.inputBusy") }),
    );
    sender.current = s;
    term.onData((d) => s.send(d, false));
    term.onBinary((d) => s.send(d, true));
    term.attachCustomKeyEventHandler((e) => !isAppShortcut(e));

    const label = () => useTerminals.getState().tabs.find((x) => x.key === tab.key)?.label ?? "";
    const requestPaste = (text: string) => {
      if (!text) return;
      if (/[\r\n]/.test(text)) {
        useTermUi.getState().requestPaste({ text, label: label(), connectionId: tab.connectionId, onConfirm: () => term.paste(text) });
      } else {
        term.paste(text);
      }
    };
    const handle: TermHandle = {
      term,
      search,
      copy: async () => {
        const sel = term.getSelection();
        if (!sel) return;
        await api.clipboardWriteText(sel).catch(() => toast({ tone: "error", title: t("toast.copyFailed") }));
      },
      paste: async () => {
        try {
          requestPaste(await api.clipboardReadText());
        } catch {
          toast({ tone: "error", title: t("toast.pasteFailed") });
        }
      },
      focus: () => term.focus(),
    };
    handles.set(tab.key, handle);

    // Native paste (middle click, menu) also goes through the confirmation.
    const onPaste = (e: ClipboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
      requestPaste(e.clipboardData?.getData("text/plain") ?? "");
    };
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey && e.shiftKey && !e.altKey)) return;
      const k = e.key.toLowerCase();
      if (k === "c") {
        e.preventDefault();
        void handle.copy();
      } else if (k === "v") {
        e.preventDefault();
        void handle.paste();
      }
    };
    host.addEventListener("paste", onPaste, true);
    host.addEventListener("keydown", onKey, true);

    // Debug attributes for E2E tests: buffer, mouse mode and size.
    const mark = () => {
      host.dataset["buffer"] = term.buffer.active.type;
      host.dataset["mouse"] = term.modes.mouseTrackingMode;
      host.dataset["cols"] = String(term.cols);
      host.dataset["rows"] = String(term.rows);
      host.dataset["cursorX"] = String(term.buffer.active.cursorX);
    };
    term.onWriteParsed(mark);

    let lastSize = "";
    const refit = () => {
      if (!host.clientWidth || !host.clientHeight) return; // hidden
      fit.fit();
      mark();
      const size = `${term.cols}x${term.rows}`;
      if (size !== lastSize && idRef.current && statusRef.current === "running") {
        lastSize = size;
        void api.terminalResize(idRef.current, term.cols, term.rows).catch(() => undefined);
      }
    };
    let raf = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(refit);
    });
    (host as HTMLDivElement & { __refit?: () => void }).__refit = () => {
      lastSize = "";
      refit();
    };

    let disposed = false;
    // Measure the font only once it is loaded, or the grid is wrong.
    void document.fonts.load(`14px ${FONT_FAMILIES.jetbrains_mono}`).finally(() => {
      if (disposed) return;
      term.open(host);
      observer.observe(host);
      refit();
      mark();
    });

    return () => {
      disposed = true;
      observer.disconnect();
      cancelAnimationFrame(raf);
      host.removeEventListener("paste", onPaste, true);
      host.removeEventListener("keydown", onKey, true);
      handles.delete(tab.key);
      s.reset();
      term.dispose();
      termRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- created once per tab
  }, [tab.key]);

  // Stream the output of the current shell (again after reconnecting).
  useEffect(() => {
    const term = termRef.current;
    const id = tab.terminalId;
    if (!term || !id) return;
    if (tab.epoch > 0) term.write(`\r\n\x1b[2m── ${separator.current} ──\x1b[0m\r\n`);
    let cancelled = false;
    let generation: number | null = null;
    let pending = 0;
    const flush = () => {
      if (cancelled || generation === null || pending === 0) return;
      const n = pending;
      pending = 0;
      void api.terminalAck(id, generation, n).catch(() => undefined);
    };
    const output = new Channel<ArrayBuffer>();
    output.onmessage = (m) => {
      if (cancelled) return;
      const bytes = toBytes(m);
      // Acknowledge once xterm.js has processed it: that is the flow control.
      term.write(bytes, () => {
        pending += bytes.length;
        flush();
      });
    };
    api
      .terminalAttach(id, output)
      .then((a) => {
        generation = a.generation;
        flush();
        const host = hostRef.current as (HTMLDivElement & { __refit?: () => void }) | null;
        host?.__refit?.();
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [tab.terminalId, tab.epoch]);

  // Follow the application theme and the terminal preferences (RF-TERM-09).
  const prefs = useSettings((s) => s.settings);
  useEffect(() => {
    const term = termRef.current;
    if (!term || !prefs) return;
    term.options.theme = terminalTheme(prefs.terminalTheme);
    term.options.fontFamily = FONT_FAMILIES[prefs.terminalFont];
    term.options.fontSize = prefs.terminalFontSize;
    term.options.scrollback = prefs.terminalScrollback;
    term.options.cursorStyle = prefs.terminalCursor;
    term.options.cursorBlink = prefs.terminalCursorBlink;
    const host = hostRef.current as (HTMLDivElement & { __refit?: () => void }) | null;
    if (host) {
      // Read by the end-to-end tests: what xterm is actually using.
      host.dataset["fontSize"] = String(term.options.fontSize);
      host.dataset["cursorStyle"] = String(term.options.cursorStyle);
      host.dataset["scrollback"] = String(term.options.scrollback);
      host.dataset["termBg"] = String(term.options.theme?.background ?? "");
    }
    host?.__refit?.();
  }, [theme, prefs]);

  // The visible tab gets the focus and the right size.
  useEffect(() => {
    if (!active) return;
    const id = requestAnimationFrame(() => {
      const host = hostRef.current as (HTMLDivElement & { __refit?: () => void }) | null;
      host?.__refit?.();
      termRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [active]);

  return (
    <div
      ref={hostRef}
      className={`absolute inset-0 px-2 py-1 ${active ? "" : "invisible"}`}
      data-terminal-key={tab.key}
      data-terminal-id={tab.terminalId ?? ""}
      data-terminal-status={tab.status}
      data-terminal-label={tab.label}
      onContextMenu={(e) => {
        e.preventDefault();
        useTermUi.getState().openMenu({ tabKey: tab.key, x: e.clientX, y: e.clientY });
      }}
    />
  );
}
