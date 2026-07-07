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

export const RISK_COLORS: Record<string, string> = {
  safe: "#2fa872",
  caution: "#d9a13b",
  keep: "#c25450",
  unknown: "#6b7280",
};

export function riskColor(
  classification: "safe" | "caution" | "keep" | null,
  unknown: boolean,
): string {
  if (unknown || classification === null) return RISK_COLORS.unknown;
  return RISK_COLORS[classification];
}

export function riskLabel(
  classification: "safe" | "caution" | "keep" | null,
  unknown: boolean,
): string {
  if (unknown || classification === null) return "Unknown (kept)";
  switch (classification) {
    case "safe":
      return "Safe to delete";
    case "caution":
      return "Review first";
    case "keep":
      return "Keep";
  }
}
