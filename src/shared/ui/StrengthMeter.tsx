import { useTranslation } from "react-i18next";

import { estimateStrength } from "./strength";

const COLORS = ["bg-danger", "bg-danger", "bg-warning", "bg-info", "bg-primary"];

export function StrengthMeter({ password }: { password: string }) {
  const { t } = useTranslation("lock");
  const score = estimateStrength(password);
  const label = t(`strength.${score}`);
  return (
    <div className="flex items-center gap-3" aria-live="polite">
      <div className="flex flex-1 gap-1" role="meter" aria-valuemin={0} aria-valuemax={4} aria-valuenow={score} aria-label={t("strength.label")} aria-valuetext={label}>
        {[0, 1, 2, 3].map((i) => (
          <span key={i} className={`h-1.5 flex-1 rounded-full ${password && i < Math.max(score, 1) ? COLORS[score] : "bg-border"}`} />
        ))}
      </div>
      <span className="w-24 text-right text-xs text-muted">{password ? label : ""}</span>
    </div>
  );
}
