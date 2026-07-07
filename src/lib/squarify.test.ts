import { describe, expect, it } from "vitest";
import { squarify } from "./squarify";

const item = (size: number) => ({ size });

describe("squarify", () => {
  it("returns an empty layout for empty input or zero total", () => {
    expect(squarify([], 0, 0, 100, 100, 0)).toEqual([]);
    expect(squarify([item(10)], 0, 0, 100, 100, 0)).toEqual([]);
  });

  it("gives a single item the whole container", () => {
    const rects = squarify([item(50)], 0, 0, 200, 100, 50);
    expect(rects).toHaveLength(1);
    expect(rects[0].w * rects[0].h).toBeCloseTo(200 * 100, 5);
  });

  it("makes areas proportional to sizes", () => {
    const items = [item(400), item(300), item(200), item(100)];
    const rects = squarify(items, 0, 0, 100, 100, 1000);
    expect(rects).toHaveLength(4);
    for (const r of rects) {
      const expectedArea = (r.item.size / 1000) * 100 * 100;
      expect(r.w * r.h).toBeCloseTo(expectedArea, 5);
    }
  });

  it("keeps every rectangle inside the container", () => {
    const items = Array.from({ length: 25 }, (_, i) => item(1 + i * 7));
    const total = items.reduce((s, x) => s + x.size, 0);
    const rects = squarify(items, 10, 20, 300, 150, total);
    for (const r of rects) {
      expect(r.x).toBeGreaterThanOrEqual(10 - 1e-6);
      expect(r.y).toBeGreaterThanOrEqual(20 - 1e-6);
      expect(r.x + r.w).toBeLessThanOrEqual(10 + 300 + 1e-6);
      expect(r.y + r.h).toBeLessThanOrEqual(20 + 150 + 1e-6);
    }
  });

  it("preserves input order in the output", () => {
    const items = [item(500), item(250), item(125), item(60), item(30)];
    const rects = squarify(items, 0, 0, 400, 300, 965);
    expect(rects.map((r) => r.item)).toEqual(items);
  });

  it("keeps aspect ratios reasonable for descending sizes", () => {
    // Sorted-descending input (how the treemap feeds it) should produce
    // blocks far closer to squares than naive slicing would.
    const items = Array.from({ length: 12 }, (_, i) => item(1000 / (i + 1)));
    const total = items.reduce((s, x) => s + x.size, 0);
    const rects = squarify(items, 0, 0, 600, 400, total);
    for (const r of rects) {
      const ratio = Math.max(r.w / r.h, r.h / r.w);
      expect(ratio).toBeLessThan(6);
    }
  });

  it("accounts for the full container area when totals match", () => {
    const items = [item(1), item(2), item(3), item(4)];
    const rects = squarify(items, 0, 0, 50, 50, 10);
    const area = rects.reduce((s, r) => s + r.w * r.h, 0);
    expect(area).toBeCloseTo(2500, 4);
  });
});
