import { Moon, Sun } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useAppStore } from "@/app/store";
import { useUpdatePrefs } from "@/shared/hooks/usePrefs";
import { Logo } from "@/shared/ui/Logo";

/** Centered layout shared by the onboarding and unlock screens. */
export function LockLayout({ children, wide = false }: { children: ReactNode; wide?: boolean }) {
  const { t } = useTranslation();
  useAppStore((s) => s.prefs.theme); // re-render when the theme changes
  const update = useUpdatePrefs();
  const dark = document.documentElement.dataset["theme"] === "dark";
  return (
    <div className="relative flex min-h-full items-center justify-center bg-bg p-6">
      <div className="absolute inset-x-0 top-0 h-64 bg-gradient-to-b from-primary-subtle to-transparent" aria-hidden />
      <button
        type="button"
        className="absolute top-4 right-4 rounded-lg p-2 text-muted hover:bg-primary-subtle hover:text-text"
        aria-label={t("theme.toggle")}
        title={t("theme.toggle")}
        onClick={() => update({ theme: dark ? "light" : "dark" })}
      >
        {dark ? <Sun className="size-5" aria-hidden /> : <Moon className="size-5" aria-hidden />}
      </button>
      <main className={`relative w-full ${wide ? "max-w-xl" : "max-w-md"}`}>
        <div className="mb-6 flex flex-col items-center gap-3">
          <Logo className="size-14" />
          <span className="text-lg font-semibold tracking-tight">{t("appName")}</span>
        </div>
        <div className="rounded-2xl border border-border bg-surface p-8 shadow-sm">{children}</div>
      </main>
    </div>
  );
}
