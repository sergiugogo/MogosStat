export type Classification = "safe" | "caution" | "keep";

export interface DriveInfo {
  path: string;
  name: string;
  total: number;
  free: number;
}

export interface Summary {
  root_path: string;
  total_size: number;
  total_files: number;
  total_dirs: number;
  safe_size: number;
  caution_size: number;
  keep_size: number;
  unknown_size: number;
  issue_count: number;
  duration_ms: number;
}

export interface ScanProgress {
  entries_scanned: number;
  current_path: string;
}

export interface TreemapNode {
  id: number;
  name: string;
  size: number;
  is_dir: boolean;
  file_count: number;
  classification: Classification | null;
  unknown: boolean;
  children: TreemapNode[];
  other_size: number;
}

export interface NodeDetails {
  id: number;
  name: string;
  path: string;
  size: number;
  is_dir: boolean;
  file_count: number;
  modified: number;
  accessed: number;
  created: number;
  classification: Classification | null;
  unknown: boolean;
  inherited: boolean;
  app_name: string | null;
  app_id: string | null;
  category: string | null;
  description: string | null;
  consequences: string | null;
  regeneration: string | null;
  typical_size: string | null;
  confidence: "verified" | "community" | "inferred" | null;
  source: string | null;
  ancestors: [number, string][];
}

export interface RecommendationGroup {
  app_id: string;
  app_name: string;
  classification: Classification;
  category: string;
  description: string;
  consequences: string | null;
  regeneration: string | null;
  typical_size: string | null;
  confidence: "verified" | "community" | "inferred";
  source: string | null;
  pattern: string;
  total_size: number;
  file_count: number;
  top_nodes: number[];
}

export interface TopFile {
  node: number;
  path: string;
  size: number;
  classification: Classification;
  /** True when no profile rule matched; shown as "Unknown (kept)". */
  unknown: boolean;
  app_name: string | null;
  accessed: number;
  modified: number;
}

export type RiskFilter = "all" | "safe" | "caution" | "keep" | "unknown";

export interface FileQuery {
  path_contains: string | null;
  risk: RiskFilter;
  min_size: number;
  min_age_days: number;
  age_from_modified: boolean;
  limit: number;
}

export interface ScanRecord {
  id: number;
  root_path: string;
  started_at: number;
  duration_ms: number;
  total_size: number;
  total_files: number;
  safe_size: number;
  caution_size: number;
  keep_size: number;
  unknown_size: number;
}

export interface AppInfo {
  id: string;
  name: string;
  category: string | null;
  description: string | null;
  website: string | null;
  installed: boolean;
  rule_count: number;
}
