/**
 * Quick Clean bucketing (spec F6): fold the safe recommendation groups into
 * the predefined one-click categories. Pure function so it is unit-testable.
 */
import type { AppInfo, RecommendationGroup } from "../types";

export interface Bucket {
  name: string;
  groups: RecommendationGroup[];
  totalSize: number;
  fileCount: number;
  /** All top nodes across the bucket's groups: the clean targets. */
  nodes: number[];
}

const BUCKET_ORDER = [
  "Browser Caches",
  "Windows & App Temp Files",
  "System Caches",
  "IDE & Tool Caches",
  "Package Manager Caches",
  "App Caches",
  "Build Artifacts",
  "Logs & Error Reports",
  "Other Safe Items",
];

function bucketName(group: RecommendationGroup, appCategory: string | null): string {
  switch (group.category) {
    case "temp":
      return "Windows & App Temp Files";
    case "log":
      return "Logs & Error Reports";
    case "build":
      return "Build Artifacts";
    case "cache":
      switch (appCategory) {
        case "browser":
          return "Browser Caches";
        case "ide":
          return "IDE & Tool Caches";
        case "runtime":
          return "Package Manager Caches";
        case "system":
          return "System Caches";
        default:
          return "App Caches";
      }
    default:
      return "Other Safe Items";
  }
}

/** Only safe groups are bucketed: Quick Clean is one-click by definition.
 * Caution groups stay in the Recommendations tab with their confirmations. */
export function bucketize(
  groups: RecommendationGroup[],
  apps: AppInfo[],
): Bucket[] {
  const appCategory = new Map(apps.map((a) => [a.id, a.category]));
  const buckets = new Map<string, Bucket>();

  for (const group of groups) {
    if (group.classification !== "safe" || group.top_nodes.length === 0) {
      continue;
    }
    const name = bucketName(group, appCategory.get(group.app_id) ?? null);
    const bucket =
      buckets.get(name) ??
      ({ name, groups: [], totalSize: 0, fileCount: 0, nodes: [] } as Bucket);
    bucket.groups.push(group);
    bucket.totalSize += group.total_size;
    bucket.fileCount += group.file_count;
    bucket.nodes.push(...group.top_nodes);
    buckets.set(name, bucket);
  }

  const out = [...buckets.values()];
  for (const bucket of out) {
    bucket.groups.sort((a, b) => b.total_size - a.total_size);
  }
  out.sort(
    (a, b) => BUCKET_ORDER.indexOf(a.name) - BUCKET_ORDER.indexOf(b.name),
  );
  return out;
}
