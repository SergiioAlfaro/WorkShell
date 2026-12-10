import { BookOpen, Info, Keyboard, Package, Search } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";

import type { AppInfo } from "@/shared/ipc/bindings/AppInfo";
import { api } from "@/shared/ipc/client";
import { Card } from "@/shared/ui/Card";

interface Component {
  name: string;
  version: string;
  license: string;
  url: string;
}

/**
 * Every keyboard shortcut of the application (RF-UI-05). The handlers live
 * in AppShell, TerminalWorkspace, TerminalView and FilePanel; this list is
 * checked against them by a unit test.
 */

/** Not translated: a name and an SPDX licence identifier. */
const AUTHOR = "Sergio Alfaro Lorite";
const LICENSE_SPDX = "GPL-3.0-or-later";
export const SHORTCUTS: { area: "global" | "terminal" | "files"; keys: string[]; action: string }[] = [
  { area: "global", keys: ["Ctrl", "1…8"], action: "sections" },
  { area: "global", keys: ["Ctrl", "L"], action: "lock" },
  { area: "global", keys: ["Ctrl", "Shift", "L"], action: "lockAnywhere" },
  { area: "global", keys: ["Ctrl", "B"], action: "sidebar" },
  { area: "global", keys: ["Ctrl", ","], action: "settings" },
  { area: "global", keys: ["F1"], action: "help" },
  { area: "terminal", keys: ["Ctrl", "Shift", "T"], action: "newTab" },
  { area: "terminal", keys: ["Ctrl", "Shift", "W"], action: "closeTab" },
  { area: "terminal", keys: ["Ctrl", "Tab"], action: "nextTab" },
  { area: "terminal", keys: ["Ctrl", "Shift", "Tab"], action: "previousTab" },
  { area: "terminal", keys: ["Ctrl", "PageDown"], action: "nextTab" },
  { area: "terminal", keys: ["Ctrl", "PageUp"], action: "previousTab" },
  { area: "terminal", keys: ["Ctrl", "Shift", "C"], action: "copy" },
  { area: "terminal", keys: ["Ctrl", "Shift", "V"], action: "paste" },
  { area: "terminal", keys: ["Ctrl", "Shift", "F"], action: "find" },
  { area: "files", keys: ["↑", "↓"], action: "move" },
  { area: "files", keys: ["Enter"], action: "open" },
  { area: "files", keys: ["Backspace"], action: "up" },
  { area: "files", keys: ["Alt", "↑"], action: "up" },
  { area: "files", keys: ["F2"], action: "rename" },
  { area: "files", keys: ["F5"], action: "transfer" },
  { area: "files", keys: ["F7"], action: "newFolder" },
  { area: "files", keys: ["Delete"], action: "delete" },
  { area: "files", keys: ["Ctrl", "A"], action: "selectAll" },
];

const AREAS = ["global", "terminal", "files"] as const;
const FIRST_STEPS = ["connect", "terminal", "transfer", "monitor", "lock"] as const;

/** Help / About (UI_UX §3.11): first steps, shortcuts, version, licences. */
export function HelpPage() {
  const { t } = useTranslation("help");
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [components, setComponents] = useState<{ rust: Component[]; npm: Component[] } | null>(null);
  const [filter, setFilter] = useState("");
  useEffect(() => {
    void api.appInfo().then(setInfo);
    // About 70 KB: loaded only here.
    void import("@/generated/third-party.json").then((m) => setComponents(m.default as { rust: Component[]; npm: Component[] }));
  }, []);
  const list = useMemo(() => {
    const all = components ? [...components.rust.map((c) => ({ ...c, kind: "Rust" })), ...components.npm.map((c) => ({ ...c, kind: "npm" }))] : [];
    const f = filter.trim().toLowerCase();
    return f ? all.filter((c) => c.name.toLowerCase().includes(f) || c.license.toLowerCase().includes(f)) : all;
  }, [components, filter]);

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-6" data-help-page>
      <Card title={t("start.title")} icon={<BookOpen className="size-4" aria-hidden />}>
        <ol className="flex list-decimal flex-col gap-2 pl-5 text-sm">
          {FIRST_STEPS.map((k) => (
            <li key={k}>{t(`start.${k}`)}</li>
          ))}
        </ol>
      </Card>

      <Card title={t("shortcuts.title")} icon={<Keyboard className="size-4" aria-hidden />}>
        <div className="grid gap-6 md:grid-cols-3">
          {AREAS.map((area) => (
            <section key={area}>
              <h3 className="mb-2 text-xs font-semibold tracking-wide text-muted uppercase">{t(`shortcuts.areas.${area}`)}</h3>
              <table className="w-full text-sm" data-shortcuts={area}>
                <tbody>
                  {SHORTCUTS.filter((s) => s.area === area).map((s) => (
                    <tr key={s.keys.join("+") + s.action} className="align-top">
                      <td className="py-1 pr-3 whitespace-nowrap">
                        {s.keys.map((k, i) => (
                          <span key={k}>
                            {i > 0 && <span className="px-0.5 text-muted">+</span>}
                            <kbd className="rounded border border-border bg-bg px-1.5 py-0.5 font-mono text-xs">{k}</kbd>
                          </span>
                        ))}
                      </td>
                      <td className="py-1">{t(`shortcuts.actions.${s.action}`)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </section>
          ))}
        </div>
        <p className="mt-4 text-xs text-muted">{t("shortcuts.terminalNote")}</p>
      </Card>

      <Card title={t("about.title")} icon={<Info className="size-4" aria-hidden />}>
        <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-2 text-sm">
          <dt className="text-muted">{t("about.version")}</dt>
          <dd data-help-version>{info?.version ?? ""}</dd>
          <dt className="text-muted">{t("about.author")}</dt>
          <dd>{AUTHOR}</dd>
          <dt className="text-muted">{t("about.license")}</dt>
          <dd>
            {t("about.licenseName")} <span className="font-mono text-xs text-muted">{`(${LICENSE_SPDX})`}</span>
          </dd>
          <dt className="text-muted">{t("about.data")}</dt>
          <dd>
            <Link to="/settings" className="text-primary hover:underline">
              {t("about.dataLink")}
            </Link>
          </dd>
        </dl>
      </Card>

      <Card title={t("components.title")} icon={<Package className="size-4" aria-hidden />}>
        <p className="mb-3 text-sm text-muted">{components ? t("components.summary", { rust: components.rust.length, npm: components.npm.length }) : ""}</p>
        <label className="relative mb-3 block">
          <span className="sr-only">{t("components.filter")}</span>
          <Search className="pointer-events-none absolute top-2.5 left-2.5 size-4 text-muted" aria-hidden />
          <input
            type="search"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder={t("components.filter")}
            className="h-9 w-full rounded-md border border-control bg-surface pr-2 pl-8 text-sm"
            data-components-filter
          />
        </label>
        <div className="max-h-96 overflow-auto rounded-lg border border-border" tabIndex={0} role="region" aria-label={t("components.title")}>
          <table className="w-full text-sm" data-components>
            <thead className="sticky top-0 bg-surface-raised text-left text-xs text-muted">
              <tr>
                <th scope="col" className="px-3 py-2 font-medium">
                  {t("components.name")}
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  {t("components.version")}
                </th>
                <th scope="col" className="px-3 py-2 font-medium">
                  {t("components.license")}
                </th>
              </tr>
            </thead>
            <tbody>
              {list.map((c) => (
                <tr key={`${c.kind}:${c.name}@${c.version}`} className="border-t border-border/60">
                  <td className="px-3 py-1.5">
                    <span className="font-mono text-xs">{c.name}</span> <span className="text-xs text-muted">{c.kind}</span>
                  </td>
                  <td className="px-3 py-1.5 font-mono text-xs text-muted">{c.version}</td>
                  <td className="px-3 py-1.5 text-xs">{c.license}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>
    </div>
  );
}
