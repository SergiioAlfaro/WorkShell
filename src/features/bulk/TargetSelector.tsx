import { Search, ShieldAlert, UserRound, X } from "lucide-react";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { useData } from "@/app/dataStore";
import type { Connection } from "@/shared/ipc/bindings/Connection";
import { groupColor } from "@/shared/ui/groupColors";

import { groupState, isSelected, label, resolveSelection, targetFlags, toggleGroup, toggleServer, UNGROUPED } from "./bulk";
import { useBulk } from "./bulkStore";

/**
 * Chooses the servers of a bulk operation: whole groups, single servers and
 * exclusions. Selecting never runs anything.
 */
export function TargetSelector() {
  const { t } = useTranslation("bulk");
  const connections = useData((s) => s.connections);
  const groups = useData((s) => s.groups);
  const selection = useBulk((s) => s.selection);
  const select = useBulk((s) => s.select);
  const [filter, setFilter] = useState("");

  const sections = useMemo(() => {
    const f = filter.trim().toLowerCase();
    const match = (c: Connection) => !f || label(c).toLowerCase().includes(f) || c.description.toLowerCase().includes(f);
    const list = [
      ...groups.map((g) => ({ id: g.id, name: g.name, color: g.color, sensitive: g.isSensitive })),
      { id: UNGROUPED, name: t("selector.ungrouped"), color: null as string | null, sensitive: false },
    ];
    return list
      .map((g) => ({ ...g, members: connections.filter((c) => (c.groupId ?? UNGROUPED) === g.id) }))
      .filter((g) => g.members.length > 0)
      .map((g) => ({ ...g, shown: g.members.filter(match) }))
      .filter((g) => g.shown.length > 0);
  }, [connections, groups, filter, t]);

  const chosen = resolveSelection(selection, connections);

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <label className="relative block">
        <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted" aria-hidden />
        <input
          className="h-9 w-full rounded-lg border border-control bg-surface pr-3 pl-9 text-sm"
          placeholder={t("selector.search")}
          aria-label={t("selector.search")}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
      </label>

      <div className="max-h-[22rem] min-h-0 overflow-y-auto rounded-lg border border-border" role="group" aria-label={t("selector.title")}>
        {sections.length === 0 && <p className="p-4 text-sm text-muted">{connections.length === 0 ? t("selector.noServers") : t("selector.noMatch")}</p>}
        {sections.map((g) => {
          const state = groupState(selection, g.id, connections);
          return (
            <div key={g.id} className="border-b border-border last:border-b-0">
              <label className="flex items-center gap-2 bg-bg px-3 py-2 text-sm font-medium">
                <input
                  type="checkbox"
                  className="size-4 accent-primary"
                  checked={state === "all"}
                  ref={(el) => {
                    if (el) el.indeterminate = state === "some";
                  }}
                  onChange={() => select(toggleGroup(selection, g.id, connections))}
                  aria-label={t("selector.wholeGroup", { name: g.name })}
                />
                {g.color && <span className="size-2.5 rounded-full" style={{ background: groupColor(g.color) }} aria-hidden />}
                <span className="flex-1 truncate">{g.name}</span>
                {g.sensitive && (
                  <span className="flex items-center gap-1 text-xs text-warning" title={t("selector.sensitive")}>
                    <ShieldAlert className="size-3.5" aria-hidden />
                    {t("selector.sensitive")}
                  </span>
                )}
                <span className="text-xs text-muted tabular-nums">{g.members.length}</span>
              </label>
              <ul>
                {g.shown.map((c) => {
                  const flags = targetFlags(c, groups);
                  return (
                    <li key={c.id}>
                      <label className="flex items-center gap-2 py-1.5 pr-3 pl-8 text-sm hover:bg-primary-subtle">
                        <input type="checkbox" className="size-4 accent-primary" checked={isSelected(selection, c)} onChange={() => select(toggleServer(selection, c))} />
                        <span className="min-w-0 flex-1 truncate">
                          {c.name} <span className="text-muted">{`${c.username}@${c.host}:${c.port}`}</span>
                        </span>
                        {flags.root && (
                          <span className="flex items-center gap-1 text-xs text-warning" title={t("selector.rootUser")}>
                            <UserRound className="size-3.5" aria-hidden />
                            {t("selector.root")}
                          </span>
                        )}
                      </label>
                    </li>
                  );
                })}
              </ul>
            </div>
          );
        })}
      </div>

      <div className="flex items-center justify-between gap-2 text-sm">
        <span className="font-medium" aria-live="polite">
          {t("selector.count", { count: chosen.length })}
        </span>
        {chosen.length > 0 && (
          <button type="button" className="text-xs text-muted hover:text-text" onClick={() => select({ groups: [], servers: [], excluded: [] })}>
            {t("selector.clear")}
          </button>
        )}
      </div>
      {chosen.length > 0 && (
        <ul className="flex max-h-32 flex-wrap gap-1.5 overflow-y-auto" aria-label={t("selector.chosen")}>
          {chosen.map((c) => (
            <li key={c.id} className="flex items-center gap-1 rounded-full border border-border bg-surface px-2 py-0.5 text-xs">
              <span className="max-w-48 truncate">{c.name}</span>
              <button type="button" className="rounded-full p-0.5 text-muted hover:text-danger" onClick={() => select(toggleServer(selection, c))} aria-label={t("selector.exclude", { name: c.name })}>
                <X className="size-3" aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
