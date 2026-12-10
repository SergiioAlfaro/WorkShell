import { describe, expect, it } from "vitest";

import { estimateStrength } from "./strength";

describe("estimateStrength", () => {
  it("rates weak passwords low", () => {
    expect(estimateStrength("")).toBe(0);
    expect(estimateStrength("abc")).toBe(0);
    expect(estimateStrength("password1234")).toBe(0);
    expect(estimateStrength("aaaaaaaaaaaaaaaa")).toBe(1);
  });
  it("rates long passphrases high", () => {
    expect(estimateStrength("correct horse battery staple")).toBe(4);
    expect(estimateStrength("Tr0mpeta-Lunar-93")).toBeGreaterThanOrEqual(3);
  });
});
