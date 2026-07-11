import { describe, expect, it } from "vitest";
import { bucketize } from "./quickclean";
import type { AppInfo, RecommendationGroup } from "../types";

function group(over: Partial<RecommendationGroup>): RecommendationGroup {
  return {
    app_id: "app",
    app_name: "App",
    classification: "safe",
    category: "cache",
    description: "",
    consequences: null,
    regeneration: null,
    typical_size: null,
    confidence: "verified",
    source: null,
    pattern: "",
    total_size: 100,
    file_count: 10,
    top_nodes: [1],
    ...over,
  };
}

function app(id: string, category: string | null): AppInfo {
  return {
    id,
    name: id,
    category,
    description: null,
    website: null,
    installed: true,
    rule_count: 1,
  };
}

describe("bucketize", () => {
  it("routes groups by rule category and app category", () => {
    const groups = [
      group({ app_id: "chrome", category: "cache", total_size: 500, top_nodes: [1, 2] }),
      group({ app_id: "vscode", category: "cache", total_size: 300, top_nodes: [3] }),
      group({ app_id: "windows", category: "temp", total_size: 200, top_nodes: [4] }),
      group({ app_id: "windows", category: "log", total_size: 50, top_nodes: [5] }),
    ];
    const apps = [
      app("chrome", "browser"),
      app("vscode", "ide"),
      app("windows", "system"),
    ];
    const buckets = bucketize(groups, apps);
    const names = buckets.map((b) => b.name);
    expect(names).toEqual([
      "Browser Caches",
      "Windows & App Temp Files",
      "IDE & Tool Caches",
      "Logs & Error Reports",
    ]);
    const browser = buckets[0];
    expect(browser.totalSize).toBe(500);
    expect(browser.nodes).toEqual([1, 2]);
  });

  it("excludes caution and keep groups entirely", () => {
    const groups = [
      group({ classification: "caution", category: "build" }),
      group({ classification: "keep", category: "cache" }),
    ];
    expect(bucketize(groups, [])).toEqual([]);
  });

  it("aggregates multiple groups into one bucket", () => {
    const groups = [
      group({ app_id: "a", total_size: 100, file_count: 1, top_nodes: [1] }),
      group({ app_id: "b", total_size: 200, file_count: 2, top_nodes: [2, 3] }),
    ];
    const buckets = bucketize(groups, []);
    expect(buckets).toHaveLength(1);
    expect(buckets[0].name).toBe("App Caches");
    expect(buckets[0].totalSize).toBe(300);
    expect(buckets[0].fileCount).toBe(3);
    expect(buckets[0].nodes).toEqual([1, 2, 3]);
    expect(buckets[0].groups[0].total_size).toBe(200);
  });
});
