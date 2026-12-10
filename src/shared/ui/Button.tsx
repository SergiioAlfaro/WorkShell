import type { ButtonHTMLAttributes, ReactNode } from "react";
import { Loader2 } from "lucide-react";

type Variant = "primary" | "secondary" | "ghost" | "danger";

const VARIANTS: Record<Variant, string> = {
  primary: "bg-primary text-on-primary hover:bg-primary-strong disabled:opacity-50",
  secondary: "border border-border bg-surface text-text hover:bg-primary-subtle disabled:opacity-50",
  ghost: "text-muted hover:bg-primary-subtle hover:text-text disabled:opacity-50",
  danger: "border border-danger/60 text-danger hover:bg-danger hover:text-white disabled:opacity-50",
};

interface Props extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  busy?: boolean;
  icon?: ReactNode;
}

export function Button({ variant = "secondary", busy = false, icon, className = "", children, disabled, autoFocus, ...rest }: Props) {
  return (
    <button
      type="button"
      {...rest}
      autoFocus={autoFocus}
      data-autofocus={autoFocus ? "" : undefined}
      disabled={disabled || busy}
      aria-busy={busy || undefined}
      className={`inline-flex h-9 items-center justify-center gap-2 rounded-lg px-4 text-sm font-medium transition-colors duration-150 disabled:cursor-not-allowed ${VARIANTS[variant]} ${className}`}
    >
      {busy ? <Loader2 className="size-4 animate-spin" aria-hidden /> : icon}
      {children}
    </button>
  );
}
