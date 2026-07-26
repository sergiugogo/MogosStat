import type { Classification } from "./types";

export function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}

/** Split form for the hero figure, which sets the unit at a smaller size. */
export function splitBytes(bytes: number): { value: string; unit: string } {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return {
    value: unit === 0 ? String(bytes) : value.toFixed(value >= 100 ? 0 : 1),
    unit: units[unit],
  };
}

export function formatDate(unixSeconds: number): string {
  if (!unixSeconds) return "-";
  return new Date(unixSeconds * 1000).toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

export function formatCount(n: number): string {
  return n.toLocaleString();
}

export function formatPercent(part: number, whole: number): string {
  if (whole <= 0 || part <= 0) return "0%";
  const pct = (part / whole) * 100;
  // A tier that holds something must never render as a flat 0%.
  if (pct < 0.1) return "<0.1%";
  return `${pct.toFixed(pct < 10 ? 1 : 0)}%`;
}

export type Tier = "safe" | "caution" | "keep" | "unknown";

/**
 * Risk tier colors: the documented status palette, used verbatim.
 *
 * These are validated rather than chosen by eye. On the treemap plot plane
 * (#1c1c1a, dark in both themes) all four clear 3:1, adjacent CVD separation
 * is OKLab dE 11.3 under protanopia and the normal-vision floor is 27.6.
 * Amber sits outside the categorical lightness band on purpose: that
 * lightness gap is exactly what keeps it apart from green when hue collapses
 * for red-green colorblind readers. On page surfaces amber falls below 3:1,
 * so every risk mark there also carries a shape glyph and a text label.
 */
export const RISK_COLORS: Record<Tier, string> = {
  safe: "#0ca30c",
  caution: "#fab219",
  keep: "#d03b3b",
  unknown: "#898781",
};

/** Ordinal age ramp: one hue, monotone lightness, young to old. */
export const AGE_RAMP = ["#184f95", "#256abf", "#3987e5", "#6da7ec", "#9ec5f4"];

export const AGE_STOPS: { maxDays: number; color: string; label: string }[] = [
  { maxDays: 30, color: AGE_RAMP[0], label: "<1m" },
  { maxDays: 90, color: AGE_RAMP[1], label: "<3m" },
  { maxDays: 365, color: AGE_RAMP[2], label: "<1y" },
  { maxDays: 730, color: AGE_RAMP[3], label: "<2y" },
  { maxDays: Infinity, color: AGE_RAMP[4], label: "2y+" },
];

export function ageColor(ageTs: number): string {
  if (ageTs === 0) return RISK_COLORS.unknown;
  const days = (Date.now() / 1000 - ageTs) / 86400;
  for (const stop of AGE_STOPS) {
    if (days < stop.maxDays) return stop.color;
  }
  return AGE_RAMP[AGE_RAMP.length - 1];
}

export function tierOf(
  classification: Classification | null,
  unknown: boolean,
): Tier {
  if (unknown || classification === null) return "unknown";
  return classification;
}

export function riskColor(
  classification: Classification | null,
  unknown: boolean,
): string {
  return RISK_COLORS[tierOf(classification, unknown)];
}

/** Full label. Never let color carry the tier on its own. */
export const TIER_LABELS: Record<Tier, string> = {
  safe: "Safe to delete",
  caution: "Review first",
  keep: "Keep",
  unknown: "Unknown, kept",
};

/** Compact label for legends and dense rows. */
export const TIER_SHORT: Record<Tier, string> = {
  safe: "Safe",
  caution: "Review",
  keep: "Keep",
  unknown: "Unknown",
};

export function riskLabel(
  classification: Classification | null,
  unknown: boolean,
): string {
  return TIER_LABELS[tierOf(classification, unknown)];
}
