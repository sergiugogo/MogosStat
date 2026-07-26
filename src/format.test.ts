import { describe, expect, it } from "vitest";
import {
  AGE_RAMP,
  AGE_STOPS,
  ageColor,
  formatBytes,
  formatPercent,
  riskColor,
  riskLabel,
  RISK_COLORS,
  splitBytes,
  tierOf,
} from "./format";

describe("formatBytes", () => {
  it("formats each magnitude", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(1048576)).toBe("1.0 MB");
    expect(formatBytes(1073741824)).toBe("1.0 GB");
    expect(formatBytes(1099511627776)).toBe("1.0 TB");
  });
});

describe("splitBytes", () => {
  it("splits value from unit for the hero figure", () => {
    expect(splitBytes(0)).toEqual({ value: "0", unit: "B" });
    expect(splitBytes(1536)).toEqual({ value: "1.5", unit: "KB" });
    // Past 100 the decimal is noise at display size, so it is dropped.
    expect(splitBytes(150 * 1024 * 1024)).toEqual({ value: "150", unit: "MB" });
  });
});

describe("formatPercent", () => {
  it("keeps a non-zero sliver visible rather than rounding it to 0%", () => {
    expect(formatPercent(1, 1_000_000)).toBe("<0.1%");
    expect(formatPercent(0, 100)).toBe("0%");
    expect(formatPercent(5, 100)).toBe("5.0%");
    expect(formatPercent(50, 100)).toBe("50%");
    expect(formatPercent(1, 0)).toBe("0%");
  });
});

describe("risk helpers", () => {
  it("treats unknown as kept regardless of classification", () => {
    expect(riskLabel(null, true)).toBe("Unknown, kept");
    expect(riskLabel("safe", true)).toBe("Unknown, kept");
    expect(riskColor(null, true)).toBe(riskColor("safe", true));
    expect(tierOf("safe", true)).toBe("unknown");
  });

  it("labels known classifications", () => {
    expect(riskLabel("safe", false)).toBe("Safe to delete");
    expect(riskLabel("caution", false)).toBe("Review first");
    expect(riskLabel("keep", false)).toBe("Keep");
  });

  /**
   * The tier colors are the validated status palette. Pinning them here means
   * a casual edit to a hex has to go through this test, and the comment in
   * format.ts explaining why they were chosen.
   */
  it("uses the validated status palette", () => {
    expect(RISK_COLORS).toEqual({
      safe: "#0ca30c",
      caution: "#fab219",
      keep: "#d03b3b",
      unknown: "#898781",
    });
  });
});

describe("age ramp", () => {
  it("is ordinal: one ordered ramp, not a set of unrelated hues", () => {
    // Every stop draws from the ramp, in ramp order.
    expect(AGE_STOPS.map((s) => s.color)).toEqual(AGE_RAMP);
    // Thresholds increase, so the ramp reads as an order.
    const bounds = AGE_STOPS.map((s) => s.maxDays);
    expect([...bounds].sort((a, b) => a - b)).toEqual(bounds);
  });

  it("maps age onto the ramp and falls back for unknown timestamps", () => {
    const day = 86400;
    const now = Date.now() / 1000;
    expect(ageColor(0)).toBe(RISK_COLORS.unknown);
    expect(ageColor(now - day)).toBe(AGE_RAMP[0]);
    expect(ageColor(now - 60 * day)).toBe(AGE_RAMP[1]);
    expect(ageColor(now - 200 * day)).toBe(AGE_RAMP[2]);
    expect(ageColor(now - 500 * day)).toBe(AGE_RAMP[3]);
    expect(ageColor(now - 2000 * day)).toBe(AGE_RAMP[4]);
  });
});
