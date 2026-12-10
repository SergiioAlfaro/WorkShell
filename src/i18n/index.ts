import i18n from "i18next";
import { initReactI18next } from "react-i18next";

export const NAMESPACES = ["common", "nav", "lock", "dashboard", "settings", "errors", "activity", "connections", "sessions", "terminal", "transfer", "monitor", "history", "help", "bulk"] as const;
export type Namespace = (typeof NAMESPACES)[number];
type Bundle = Record<string, unknown>;

// English is the fallback and ships in the main bundle; every other
// language is loaded when chosen (RNF-10/12: less JavaScript at start-up).
const english = import.meta.glob<Bundle>("./locales/en/*.json", { eager: true, import: "default" });
const others = import.meta.glob<Bundle>(["./locales/*/*.json", "!./locales/en/*.json"], { import: "default" });

const nsOf = (path: string) => path.slice(path.lastIndexOf("/") + 1, -".json".length);
const langOf = (path: string) => path.split("/")[2] ?? "";

export const resourcesEn = Object.fromEntries(Object.entries(english).map(([path, b]) => [nsOf(path), b])) as Record<Namespace, Bundle>;

/** Languages that have translation files. */
export const AVAILABLE = new Set(["en", ...Object.keys(others).map(langOf)]);

const loaded = new Set<string>(["en"]);

/** Loads every namespace of a language (no-op for English or if loaded). */
export async function loadLanguage(code: string): Promise<void> {
  if (loaded.has(code) || !AVAILABLE.has(code)) return;
  await Promise.all(
    NAMESPACES.map(async (ns) => {
      const load = others[`./locales/${code}/${ns}.json`];
      if (load) i18n.addResourceBundle(code, ns, await load(), true, true);
    }),
  );
  loaded.add(code);
}

/** Every bundle of every language (tests only: loads them all). */
export async function allResources(): Promise<Record<string, Record<string, Bundle>>> {
  const out: Record<string, Record<string, Bundle>> = { en: resourcesEn };
  for (const [path, load] of Object.entries(others)) {
    (out[langOf(path)] ??= {})[nsOf(path)] = await load();
  }
  return out;
}

/** Languages in the required order (UI_UX_DESIGN §7). Endonyms are not translated. */
export const LANGUAGES = [
  { code: "en", name: "English" },
  { code: "es", name: "Español" },
  { code: "ca", name: "Català" },
  { code: "gl", name: "Galego" },
  { code: "eu", name: "Euskara" },
  { code: "fr", name: "Français" },
  { code: "it", name: "Italiano" },
  { code: "pt", name: "Português" },
] as const;

export type LanguageCode = (typeof LANGUAGES)[number]["code"];

export function isAvailable(code: string): boolean {
  return AVAILABLE.has(code);
}

/**
 * All eight languages are complete (the parity test enforces it). These
 * fallbacks only matter if a key is ever missing: Catalan, Galician and Basque
 * fall back to Spanish first, everything else to English.
 */
const FALLBACKS: Record<string, string[]> = {
  ca: ["es", "en"],
  gl: ["es", "en"],
  eu: ["es", "en"],
  default: ["en"],
};

/** Picks the UI language from the saved preference or the system locale. */
export function resolveLanguage(saved: string | null | undefined, systemLocales: readonly string[] = navigator.languages): string {
  if (saved) return saved;
  for (const locale of systemLocales) {
    const base = locale.toLowerCase().split("-")[0] ?? "";
    if (isAvailable(base)) return base;
    const fb = FALLBACKS[base];
    if (fb?.[0]) return fb[0];
  }
  return "en";
}

void i18n.use(initReactI18next).init({
  resources: { en: resourcesEn },
  partialBundledLanguages: true,
  lng: "en",
  fallbackLng: FALLBACKS,
  ns: NAMESPACES,
  defaultNS: "common",
  interpolation: { escapeValue: false }, // React already escapes
  returnNull: false,
});

export default i18n;
