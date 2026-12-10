import { useId, type InputHTMLAttributes, type ReactNode } from "react";

interface FieldProps extends InputHTMLAttributes<HTMLInputElement> {
  label: string;
  hint?: ReactNode;
  error?: string | null;
}

/** Labelled text input with optional hint and error, wired for screen readers. */
export function Field({ label, hint, error, className = "", ...rest }: FieldProps) {
  const id = useId();
  const hintId = `${id}-hint`;
  const errId = `${id}-err`;
  const describedBy = [hint ? hintId : null, error ? errId : null].filter(Boolean).join(" ") || undefined;
  return (
    <div className={`flex flex-col gap-1.5 ${className}`}>
      <label htmlFor={id} className="text-sm font-medium text-text">
        {label}
      </label>
      <input
        id={id}
        aria-invalid={error ? true : undefined}
        aria-describedby={describedBy}
        className="h-10 rounded-lg border border-control bg-surface px-3 text-sm text-text placeholder:text-muted focus:border-primary focus:outline-none aria-invalid:border-danger"
        {...rest}
      />
      {hint && (
        <p id={hintId} className="text-xs text-muted">
          {hint}
        </p>
      )}
      {error && (
        <p id={errId} role="alert" className="text-xs font-medium text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

/** Password input: never revealable, no autocomplete, no spellcheck (SECURITY §5). */
export function PasswordField(props: Omit<FieldProps, "type">) {
  return <Field type="password" autoComplete="off" spellCheck={false} autoCorrect="off" autoCapitalize="off" {...props} />;
}
