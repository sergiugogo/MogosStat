import { useState } from "react";
import type { Summary } from "../types";
import {
  formatBytes,
  formatPercent,
  RISK_COLORS,
  TIER_LABELS,
  TIER_SHORT,
  type Tier,
} from "../format";

/**
 * The tier's shape. Risk is encoded by shape as well as color everywhere it
 * appears on a page surface, because the amber tier sits below 3:1 there and
 * because hue alone is not a safe channel for a red/amber/green scale.
 */
export function Glyph({ tier }: { tier: Tier }) {
  return <span className="glyph" data-tier={tier} aria-hidden="true" />;
}

export function RiskChip({ tier, short = false }: { tier: Tier; short?: boolean }) {
  return (
    <span className="risk-chip">
      <Glyph tier={tier} />
      {short ? TIER_SHORT[tier] : TIER_LABELS[tier]}
    </span>
  );
}

const TIER_ORDER: Tier[] = ["safe", "caution", "keep", "unknown"];

export function tierSizes(summary: Summary): Record<Tier, number> {
  return {
    safe: summary.safe_size,
    caution: summary.caution_size,
    keep: summary.keep_size,
    unknown: summary.unknown_size,
  };
}

/**
 * Stacked composition of one scan by risk tier, with a legend that is always
 * present. Hovering a legend entry dims the others so a thin segment can
 * still be located.
 */
export function CompositionBar({
  summary,
  onSelect,
}: {
  summary: Summary;
  onSelect?: (tier: Tier) => void;
}) {
  const [active, setActive] = useState<Tier | null>(null);
  const sizes = tierSizes(summary);
  const total = Math.max(
    TIER_ORDER.reduce((sum, t) => sum + sizes[t], 0),
    1,
  );

  return (
    <div className="composition">
      <div
        className="comp-track"
        data-dimmed={active !== null}
        role="img"
        aria-label={TIER_ORDER.map(
          (t) => `${TIER_SHORT[t]} ${formatBytes(sizes[t])}`,
        ).join(", ")}
      >
        {TIER_ORDER.filter((t) => sizes[t] > 0).map((t) => (
          <button
            key={t}
            className="comp-seg"
            data-active={active === t}
            style={{
              width: `${(sizes[t] / total) * 100}%`,
              background: RISK_COLORS[t],
            }}
            title={`${TIER_LABELS[t]}: ${formatBytes(sizes[t])}`}
            onMouseEnter={() => setActive(t)}
            onMouseLeave={() => setActive(null)}
            onFocus={() => setActive(t)}
            onBlur={() => setActive(null)}
            onClick={() => onSelect?.(t)}
          >
            <span className="sr-only">
              {TIER_LABELS[t]}: {formatBytes(sizes[t])}
            </span>
          </button>
        ))}
      </div>
      <div className="comp-legend">
        {TIER_ORDER.map((t) => (
          <button
            key={t}
            className="legend-item"
            onMouseEnter={() => setActive(t)}
            onMouseLeave={() => setActive(null)}
            onFocus={() => setActive(t)}
            onBlur={() => setActive(null)}
            onClick={() => onSelect?.(t)}
          >
            <Glyph tier={t} />
            <span className="legend-value">{formatBytes(sizes[t])}</span>
            <span className="legend-name">{TIER_SHORT[t]}</span>
            <span className="legend-pct">{formatPercent(sizes[t], total)}</span>
          </button>
        ))}
      </div>
    </div>
  );
}

export function Tile({
  label,
  value,
  note,
  trend,
}: {
  label: string;
  value: string;
  note?: string;
  trend?: "up" | "down";
}) {
  return (
    <div className="tile">
      <span className="tile-label">{label}</span>
      <span className="tile-value">{value}</span>
      {note && <span className={`tile-note ${trend ?? ""}`}>{note}</span>}
    </div>
  );
}

export function Empty({
  title,
  children,
}: {
  title: string;
  children: React.ReactNode;
}) {
  return (
    <div className="empty">
      <h2 className="empty-title">{title}</h2>
      <div className="empty-body">{children}</div>
    </div>
  );
}
