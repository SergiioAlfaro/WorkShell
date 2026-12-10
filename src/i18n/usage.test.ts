import { describe, expect, it } from "vitest";

import sameAsEnglish from "./same-as-english.json";
import { NAMESPACES, allResources } from "./index";

/**
 * Two guards for the centralised translations:
 *  1. every key the code asks for with a literal t("…") exists in English
 *     (and therefore, by the parity test, in all eight languages);
 *  2. a text left identical to English in another language is a forgotten
 *     translation, unless it is listed in same-as-english.json (product
 *     names, units, formats and words that really are the same).
 */

type Tree = Record<string, unknown>;
const sources = import.meta.glob(["/src/**/*.{ts,tsx}", "!/src/**/*.test.{ts,tsx}", "!/src/i18n/**", "!/src/generated/**"], {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

function has(tree: unknown, path: string): boolean {
  let node: unknown = tree;
  for (const part of path.split(".")) {
    if (typeof node !== "object" || node === null || !(part in (node as Tree))) return false;
    node = (node as Tree)[part];
  }
  return true;
}

/** Keys with plural forms are looked up as key_one / key_other. */
function exists(en: Record<string, Tree>, ns: string, key: string): boolean {
  const tree = en[ns];
  return has(tree, key) || has(tree, `${key}_one`) || has(tree, `${key}_other`);
}

function flat(obj: unknown, prefix = ""): Record<string, string> {
  if (typeof obj !== "object" || obj === null) return { [prefix]: String(obj) };
  return Object.assign({}, ...Object.entries(obj).map(([k, v]) => flat(v, prefix ? `${prefix}.${k}` : k)));
}

describe("translation keys used by the code", () => {
  it("finds the sources to scan", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(40);
  });

  it("every literal t() key exists in English", async () => {
    const en = (await allResources())["en"] as unknown as Record<string, Tree>;
    const missing: string[] = [];
    let checked = 0;
    for (const [file, code] of Object.entries(sources)) {
      // Bindings in source order: `const { t } = useTranslation(["a", "b"])` or `{ t: tc } = useTranslation("common")`.
      const binding = /const \{\s*t(?:\s*:\s*(\w+))?[^}]*\}\s*=\s*useTranslation\(([^)]*)\)/g;
      const marks: { at: number; name: string; ns: string[] }[] = [];
      for (const m of code.matchAll(binding)) {
        const ns = [...(m[2] ?? "").matchAll(/"([\w-]+)"/g)].map((x) => x[1]!);
        marks.push({ at: m.index!, name: m[1] ?? "t", ns: ns.length ? ns : ["common"] });
      }
      for (const name of new Set(marks.map((m) => m.name))) {
        const call = new RegExp(`(?<![\\w.])${name}\\(\\s*(["'\`])([^"'\`$]+?)(\\$\\{)?\\1?[,)]`, "g");
        for (const m of code.matchAll(call)) {
          const quote = m[1];
          let key = m[2]!;
          const dynamic = quote === "`" && !!m[3];
          const scope = marks.filter((x) => x.name === name && x.at < m.index!).pop();
          if (!scope) continue;
          let namespaces = scope.ns;
          if (key.includes(":")) {
            const [ns, rest] = key.split(":") as [string, string];
            namespaces = [ns];
            key = rest;
          }
          if (dynamic) key = key.replace(/\.$/, ""); // t(`status.${x}`): the prefix must exist
          if (!key) continue;
          checked++;
          if (!namespaces.some((ns) => NAMESPACES.includes(ns as never) && exists(en, ns, key))) {
            missing.push(`${file}: ${name}("${key}") in [${namespaces.join(", ")}]`);
          }
        }
      }
    }
    expect(checked).toBeGreaterThan(500);
    expect(missing).toEqual([]);
  });
});

describe("no forgotten English", () => {
  it("texts identical to English are only the allowed ones", async () => {
    const resources = await allResources();
    const allow = sameAsEnglish as Record<string, string[]>;
    const offenders: string[] = [];
    for (const lang of Object.keys(resources).filter((l) => l !== "en")) {
      const allowed = new Set([...(allow["*"] ?? []), ...(allow[lang] ?? [])]);
      for (const ns of NAMESPACES) {
        const en = flat(resources["en"]![ns]);
        const tr = flat(resources[lang]![ns]);
        for (const [key, value] of Object.entries(tr)) {
          const id = `${ns}.${key}`;
          if (value === en[key] && /[A-Za-z]{2}/.test(value.replace(/\{\{\w+\}\}/g, "")) && !allowed.has(id)) {
            offenders.push(`${lang}: ${id} = "${value}"`);
          }
        }
      }
    }
    expect(offenders).toEqual([]);
  });

  it("the allow-list has no stale entries", async () => {
    const resources = await allResources();
    const allow = sameAsEnglish as Record<string, string[]>;
    const stale: string[] = [];
    for (const [lang, ids] of Object.entries(allow)) {
      if (lang.startsWith("_")) continue;
      const langs = lang === "*" ? Object.keys(resources).filter((l) => l !== "en") : [lang];
      for (const id of ids) {
        const [ns, ...rest] = id.split(".");
        const key = rest.join(".");
        const en = flat(resources["en"]![ns!])[key];
        if (en === undefined) stale.push(`${lang}: ${id} (no such key)`);
        else if (lang !== "*" && langs.every((l) => flat(resources[l]![ns!])[key] !== en)) stale.push(`${lang}: ${id} (now translated)`);
      }
    }
    expect(stale).toEqual([]);
  });
});
