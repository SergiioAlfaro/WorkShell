import { useTranslation } from "react-i18next";

import type { NavItem } from "./navigation";

/** Placeholder for modules that are planned but not built yet. */
export function ComingSoon({ item }: { item: NavItem }) {
  const { t } = useTranslation(["common", "nav"]);
  const Icon = item.icon;
  return (
    <div className="mx-auto mt-16 flex max-w-md flex-col items-center gap-4 text-center">
      <span className="rounded-2xl bg-primary-subtle p-5 text-primary">
        <Icon className="size-10" aria-hidden />
      </span>
      <h2 className="text-xl font-semibold">{t("comingSoon.title", { module: t(`nav:${item.key}`) })}</h2>
      <p className="text-muted">{t("comingSoon.body")}</p>
      <span className="rounded-full border border-border px-3 py-1 text-xs text-muted">{t("comingSoon.badge")}</span>
    </div>
  );
}
