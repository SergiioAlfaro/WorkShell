/** Closed group palette (UI_UX §1.1): readable on both themes, no greens. */
export const GROUP_COLORS: Record<string, string> = {
  violet: "#8b5cf6",
  indigo: "#6366f1",
  blue: "#3b82f6",
  cyan: "#06b6d4",
  pink: "#ec4899",
  red: "#ef4444",
  orange: "#f97316",
  amber: "#f59e0b",
  slate: "#64748b",
  fuchsia: "#d946ef",
};

export const groupColor = (id: string | null | undefined) => (id && GROUP_COLORS[id]) || "transparent";
