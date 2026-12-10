import { AlertTriangle, CheckCircle2, Info, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { create } from "zustand";

type Tone = "success" | "error" | "warning" | "info";
interface Toast {
  id: number;
  tone: Tone;
  title: string;
  body?: string;
}

interface ToastStore {
  toasts: Toast[];
  push: (t: Omit<Toast, "id">) => void;
  dismiss: (id: number) => void;
}

let next = 1;
export const useToasts = create<ToastStore>((set) => ({
  toasts: [],
  push: (t) => {
    const id = next++;
    set((s) => ({ toasts: [...s.toasts.slice(-4), { ...t, id }] }));
    // Errors stay until dismissed (UI_UX §4); the rest disappear.
    if (t.tone !== "error") setTimeout(() => useToasts.getState().dismiss(id), 5000);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

export const toast = (t: Omit<Toast, "id">) => useToasts.getState().push(t);

const ICON = { success: CheckCircle2, error: AlertTriangle, warning: AlertTriangle, info: Info };
const COLOR = { success: "text-success", error: "text-danger", warning: "text-warning", info: "text-info" };

export function Toaster() {
  const { t } = useTranslation();
  const toasts = useToasts((s) => s.toasts);
  const dismiss = useToasts((s) => s.dismiss);
  return (
    <div className="pointer-events-none fixed right-4 bottom-10 z-[60] flex w-96 flex-col gap-2" aria-live="polite">
      {toasts.map((x) => {
        const Icon = ICON[x.tone];
        return (
          <div key={x.id} role={x.tone === "error" ? "alert" : "status"} className="pointer-events-auto flex items-start gap-3 rounded-lg border border-border bg-surface-raised p-3 shadow-lg">
            <Icon className={`mt-0.5 size-4 shrink-0 ${COLOR[x.tone]}`} aria-hidden />
            <div className="min-w-0 flex-1 text-sm">
              <p className="font-medium">{x.title}</p>
              {x.body && <p className="mt-0.5 text-muted">{x.body}</p>}
            </div>
            <button type="button" onClick={() => dismiss(x.id)} className="rounded p-0.5 text-muted hover:text-text" aria-label={t("actions.close")}>
              <X className="size-4" aria-hidden />
            </button>
          </div>
        );
      })}
    </div>
  );
}
