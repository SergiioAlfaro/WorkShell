import { describe, expect, it } from "vitest";

import en from "@/i18n/locales/en/help.json";
import dashEn from "@/i18n/locales/en/dashboard.json";
import { SHORTCUTS } from "@/features/help/HelpPage";

import { DEFAULT_LAYOUT, moveCard } from "./DashboardPage";

const order = (l: typeof DEFAULT_LAYOUT) => l.map((p) => p.card);

describe("dashboard layout", () => {
  it("default layout has every card once, all visible, with a label", () => {
    const cards = order(DEFAULT_LAYOUT);
    expect(new Set(cards).size).toBe(cards.length);
    expect(cards.length).toBe(9);
    expect(DEFAULT_LAYOUT.every((p) => p.visible)).toBe(true);
    for (const c of cards) expect(dashEn.cards[c as keyof typeof dashEn.cards], c).toBeTruthy();
  });

  it("moves a card up and down and leaves the original untouched", () => {
    const down = moveCard(DEFAULT_LAYOUT, "status", 1);
    expect(order(down).slice(0, 2)).toEqual(["quick_actions", "status"]);
    expect(order(DEFAULT_LAYOUT)[0]).toBe("status");
    expect(order(moveCard(down, "status", -1))).toEqual(order(DEFAULT_LAYOUT));
  });

  it("does nothing at the edges or for an unknown card", () => {
    expect(moveCard(DEFAULT_LAYOUT, "status", -1)).toBe(DEFAULT_LAYOUT);
    expect(moveCard(DEFAULT_LAYOUT, "recent_activity", 1)).toBe(DEFAULT_LAYOUT);
    expect(moveCard(DEFAULT_LAYOUT, "nope" as never, 1)).toBe(DEFAULT_LAYOUT);
  });

  it("skips hidden cards when moving", () => {
    const layout = DEFAULT_LAYOUT.map((p) => (p.card === "quick_actions" ? { ...p, visible: false } : p));
    expect(order(moveCard(layout, "status", 1)).slice(0, 3)).toEqual(["stats", "quick_actions", "status"]);
  });
});

describe("shortcut list", () => {
  it("every shortcut has a translated action and no duplicate key combination", () => {
    const seen = new Set<string>();
    for (const s of SHORTCUTS) {
      expect(en.shortcuts.actions[s.action as keyof typeof en.shortcuts.actions], s.action).toBeTruthy();
      const combo = `${s.area}:${s.keys.join("+")}`;
      expect(seen.has(combo), combo).toBe(false);
      seen.add(combo);
    }
  });

  it("documents the help and settings shortcuts", () => {
    const global = SHORTCUTS.filter((s) => s.area === "global").map((s) => s.keys.join("+"));
    expect(global).toEqual(expect.arrayContaining(["F1", "Ctrl+,", "Ctrl+L", "Ctrl+Shift+L"]));
  });
});
