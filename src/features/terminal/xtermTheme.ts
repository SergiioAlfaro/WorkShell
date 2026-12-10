import type { ITheme } from "@xterm/xterm";

/**
 * Terminal palettes. The interface has no green, but the 16 ANSI colours are
 * the server's content and keep their meaning (green stays green).
 */
const ANSI_DARK = {
  black: "#1f1b2b",
  red: "#f87171",
  green: "#4ade80",
  yellow: "#facc15",
  blue: "#60a5fa",
  magenta: "#c084fc",
  cyan: "#22d3ee",
  white: "#d4d0de",
  brightBlack: "#6b6580",
  brightRed: "#fca5a5",
  brightGreen: "#86efac",
  brightYellow: "#fde68a",
  brightBlue: "#93c5fd",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#ffffff",
};

const ANSI_LIGHT = {
  black: "#1a1625",
  red: "#c81e1e",
  green: "#15803d",
  yellow: "#a16207",
  blue: "#1d4ed8",
  magenta: "#9333ea",
  cyan: "#0e7490",
  white: "#d4d0de",
  brightBlack: "#5e5870",
  brightRed: "#dc2626",
  brightGreen: "#16a34a",
  brightYellow: "#ca8a04",
  brightBlue: "#2563eb",
  brightMagenta: "#a855f7",
  brightCyan: "#0891b2",
  brightWhite: "#ffffff",
};

export const DARK_THEME: ITheme = {
  background: "#0f0d16",
  foreground: "#eceaf2",
  cursor: "#c4b5fd",
  cursorAccent: "#0f0d16",
  selectionBackground: "#7c3aed80",
  ...ANSI_DARK,
};

export const LIGHT_THEME: ITheme = {
  background: "#ffffff",
  foreground: "#1a1625",
  cursor: "#7c3aed",
  cursorAccent: "#ffffff",
  selectionBackground: "#c4b5fd99",
  ...ANSI_LIGHT,
};

export const isDarkTheme = () => document.documentElement.dataset["theme"] === "dark";

/** The palette for the terminal-theme preference ("auto" follows the app). */
export function terminalTheme(pref: "auto" | "dark" | "light" | undefined): ITheme {
  const dark = pref === "dark" || ((pref ?? "auto") === "auto" && isDarkTheme());
  return dark ? DARK_THEME : LIGHT_THEME;
}

export const FONT_FAMILIES = {
  jetbrains_mono: '"JetBrains Mono Variable", ui-monospace, monospace',
  system_monospace: "ui-monospace, monospace",
} as const;
