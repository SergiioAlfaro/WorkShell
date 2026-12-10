import * as RD from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: ReactNode;
  description?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  size?: "sm" | "md" | "lg";
  /** Prevents closing with Escape / outside click (security prompts). */
  modal?: boolean;
  tone?: "default" | "warning" | "danger";
}

const SIZES = { sm: "w-[min(28rem,94vw)]", md: "w-[min(36rem,94vw)]", lg: "w-[min(52rem,96vw)]" };
const TONES = { default: "", warning: "border-t-4 border-t-warning", danger: "border-t-4 border-t-danger" };

export function Dialog({ open, onOpenChange, title, description, children, footer, size = "md", modal = false, tone = "default" }: Props) {
  const { t } = useTranslation();
  const block = modal ? (e: Event) => e.preventDefault() : undefined;
  // Another dialog opening on top (e.g. a host-key prompt during a test)
  // must not dismiss this one.
  const outside = (e: Event) => {
    const target = e.target as Element | null;
    if (modal || target?.closest?.('[role="dialog"],[role="alertdialog"]')) e.preventDefault();
  };
  // Radix focuses the first focusable element; honour an explicit choice
  // (the safe action) marked with data-autofocus.
  const initialFocus = (e: Event) => {
    const el = (e.currentTarget as HTMLElement | null)?.querySelector<HTMLElement>("[data-autofocus]");
    if (el) {
      e.preventDefault();
      el.focus();
    }
  };
  return (
    <RD.Root open={open} onOpenChange={onOpenChange}>
      <RD.Portal>
        <RD.Overlay className="fixed inset-0 z-40 bg-black/50" />
        <RD.Content
          onOpenAutoFocus={initialFocus}
          onEscapeKeyDown={block}
          onPointerDownOutside={outside}
          onInteractOutside={outside}
          className={`fixed top-1/2 left-1/2 z-50 flex max-h-[90vh] -translate-x-1/2 -translate-y-1/2 flex-col rounded-xl border border-border bg-surface-raised shadow-xl ${SIZES[size]} ${TONES[tone]}`}
        >
          <div className="flex items-start justify-between gap-4 border-b border-border px-6 py-4">
            <div>
              <RD.Title className="text-lg font-semibold">{title}</RD.Title>
              {description ? <RD.Description className="mt-1 text-sm text-muted">{description}</RD.Description> : <RD.Description className="sr-only">{title}</RD.Description>}
            </div>
            {!modal && (
              <RD.Close className="rounded-lg p-1.5 text-muted hover:bg-primary-subtle hover:text-text" aria-label={t("actions.close")}>
                <X className="size-4" aria-hidden />
              </RD.Close>
            )}
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">{children}</div>
          {footer && <div className="flex justify-end gap-2 border-t border-border px-6 py-4">{footer}</div>}
        </RD.Content>
      </RD.Portal>
    </RD.Root>
  );
}
