import { useCallback, useEffect } from "react";

import { useAppStore } from "@/app/store";
import i18n, { loadLanguage, resolveLanguage } from "@/i18n";
import type { Prefs } from "@/shared/ipc/bindings/Prefs";
import { api } from "@/shared/ipc/client";

function systemDark(): boolean {
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? false;
}

/** Applies theme and language to the document whenever prefs change. */
export function useApplyPrefs() {
  const prefs = useAppStore((s) => s.prefs);

  useEffect(() => {
    const apply = () => {
      const dark = prefs.theme === "dark" || (prefs.theme === "system" && systemDark());
      document.documentElement.dataset["theme"] = dark ? "dark" : "light";
    };
    apply();
    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    mq?.addEventListener("change", apply);
    return () => mq?.removeEventListener("change", apply);
  }, [prefs.theme]);

  useEffect(() => {
    const lang = resolveLanguage(prefs.language);
    let current = true;
    void loadLanguage(lang)
      .catch(() => undefined)
      .then(() => {
        if (!current) return;
        void i18n.changeLanguage(lang);
        document.documentElement.lang = lang;
      });
    return () => {
      current = false;
    };
  }, [prefs.language]);
}

/** Updates prefs optimistically and persists them (readable while locked). */
export function useUpdatePrefs() {
  const setPrefs = useAppStore((s) => s.setPrefs);
  return useCallback(
    async (patch: Partial<Prefs>) => {
      const next = { ...useAppStore.getState().prefs, ...patch };
      setPrefs(next);
      try {
        setPrefs(await api.prefsSet(next));
      } catch {
        // Keep the in-memory choice; it will be retried on the next change.
      }
    },
    [setPrefs],
  );
}
