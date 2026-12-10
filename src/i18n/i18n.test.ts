import { describe, expect, it } from "vitest";

import { LANGUAGES, NAMESPACES, allResources, resolveLanguage } from "./index";

function keys(obj: unknown, prefix = ""): string[] {
  if (typeof obj !== "object" || obj === null) return [prefix];
  return Object.entries(obj).flatMap(([k, v]) => keys(v, prefix ? `${prefix}.${k}` : k));
}

describe("translations", () => {
  it("every available language has exactly the same keys as English", async () => {
    const resources = await allResources();
    for (const ns of NAMESPACES) {
      const en = keys(resources["en"]![ns]).sort();
      for (const lang of Object.keys(resources)) {
        expect(keys(resources[lang]![ns]).sort(), `${lang}/${ns}`).toEqual(en);
      }
    }
  });

  it("no translation is empty", async () => {
    const resources = await allResources();
    for (const lang of Object.keys(resources)) {
      for (const ns of NAMESPACES) {
        const flat = JSON.stringify(resources[lang]![ns]);
        expect(flat).not.toMatch(/:""/);
      }
    }
  });

  it("languages keep the required order", () => {
    expect(LANGUAGES.map((l) => l.code)).toEqual(["en", "es", "ca", "gl", "eu", "fr", "it", "pt"]);
  });

  it("all eight languages are available", async () => {
    const resources = await allResources();
    expect(Object.keys(resources).sort()).toEqual(["ca", "en", "es", "eu", "fr", "gl", "it", "pt"]);
  });

  it("resolves the language from preference or system", () => {
    expect(resolveLanguage("es", ["en-US"])).toBe("es");
    expect(resolveLanguage(null, ["es-ES"])).toBe("es");
    expect(resolveLanguage(null, ["ca-ES"])).toBe("ca");
    expect(resolveLanguage(null, ["eu-ES"])).toBe("eu");
    expect(resolveLanguage(null, ["gl-ES"])).toBe("gl");
    expect(resolveLanguage(null, ["fr-FR"])).toBe("fr");
    expect(resolveLanguage(null, ["it-IT"])).toBe("it");
    expect(resolveLanguage(null, ["pt-PT"])).toBe("pt");
    expect(resolveLanguage(null, ["pt-BR"])).toBe("pt");
    expect(resolveLanguage(null, ["de-DE"])).toBe("en");
  });
});
