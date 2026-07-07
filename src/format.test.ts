import { describe, expect, it } from "vitest";
import { formatBytes, riskColor, riskLabel } from "./format";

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

describe("risk helpers", () => {
  it("treats unknown as kept regardless of classification", () => {
    expect(riskLabel(null, true)).toBe("Unknown (kept)");
    expect(riskLabel("safe", true)).toBe("Unknown (kept)");
    expect(riskColor(null, true)).toBe(riskColor("safe", true));
  });

  it("labels known classifications", () => {
    expect(riskLabel("safe", false)).toBe("Safe to delete");
    expect(riskLabel("caution", false)).toBe("Review first");
    expect(riskLabel("keep", false)).toBe("Keep");
  });
});
