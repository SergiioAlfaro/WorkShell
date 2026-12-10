import { Fingerprint, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { ConfirmSmall } from "@/features/connections/ConnectionsPage";
import type { AppError } from "@/shared/ipc/bindings/AppError";
import type { KnownHostEntry } from "@/shared/ipc/bindings/KnownHostEntry";
import { api } from "@/shared/ipc/client";
import { Card } from "@/shared/ui/Card";
import { ErrorMessage } from "@/shared/ui/ErrorMessage";

/** RF-SEC-09: app entries removable; system and user entries read-only. */
export function KnownHostsSection() {
  const { t } = useTranslation("settings");
  const [entries, setEntries] = useState<KnownHostEntry[]>([]);
  const [filter, setFilter] = useState("");
  const [removing, setRemoving] = useState<KnownHostEntry | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const load = useCallback(() => api.knownHostsList().then(setEntries, (e) => setError(e as AppError)), []);
  useEffect(() => {
    void load();
    if (window.location.hash.endsWith("#known-hosts")) document.getElementById("known-hosts")?.scrollIntoView();
  }, [load]);

  const q = filter.trim().toLowerCase();
  const shown = entries.filter((e) => !q || e.host.toLowerCase().includes(q) || e.fingerprint.toLowerCase().includes(q));

  return (
    <div id="known-hosts">
      <Card title={t("knownHosts.title")} icon={<Fingerprint className="size-4" aria-hidden />}>
        <p className="mb-3 text-sm text-muted">{t("knownHosts.hint")}</p>
        <input
          type="search"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder={t("knownHosts.filter")}
          aria-label={t("knownHosts.filter")}
          className="mb-3 h-9 w-full rounded-lg border border-control bg-surface px-3 text-sm"
        />
        <ErrorMessage error={error} />
        {shown.length === 0 ? (
          <p className="text-sm text-muted">{t("knownHosts.empty")}</p>
        ) : (
          <div className="max-h-96 overflow-auto rounded-lg border border-border">
            <table className="w-full text-sm">
              <thead className="sticky top-0 bg-surface text-left text-xs text-muted">
                <tr>
                  <th className="px-3 py-2 font-medium">{t("knownHosts.host")}</th>
                  <th className="px-3 py-2 font-medium">{t("knownHosts.type")}</th>
                  <th className="px-3 py-2 font-medium">{t("knownHosts.fingerprint")}</th>
                  <th className="px-3 py-2" />
                </tr>
              </thead>
              <tbody className="divide-y divide-border">
                {shown.map((e) => (
                  <tr key={`${e.path}:${e.line}`}>
                    <td className="px-3 py-2">
                      <span className={e.hashed ? "text-muted italic" : "font-mono text-xs"}>{e.hashed ? t("knownHosts.hashed") : e.host}</span>
                      <span className="block text-xs text-muted">{t(`knownHosts.source.${e.source}`)}{e.marker ? ` · ${t("knownHosts.marker")}` : ""}</span>
                    </td>
                    <td className="px-3 py-2 font-mono text-xs">{e.keyType}</td>
                    <td className="px-3 py-2 font-mono text-xs break-all" data-selectable>{e.fingerprint}</td>
                    <td className="px-3 py-2 text-right">
                      {e.removable && (
                        <button type="button" className="rounded p-1 text-muted hover:text-danger" onClick={() => setRemoving(e)} aria-label={t("knownHosts.remove")} title={t("knownHosts.remove")}>
                          <Trash2 className="size-4" aria-hidden />
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      {removing && (
        <ConfirmSmall
          title={t("knownHosts.remove")}
          body={t("knownHosts.removeConfirm", { host: removing.host })}
          confirm={t("knownHosts.remove")}
          busy={busy}
          onCancel={() => setRemoving(null)}
          onConfirm={async () => {
            setBusy(true);
            try {
              await api.knownHostRemove(removing.line, removing.fingerprint);
              await load();
            } catch (e) {
              setError(e as AppError);
            } finally {
              setBusy(false);
              setRemoving(null);
            }
          }}
        />
      )}
    </div>
  );
}
