import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  DriveInfo,
  FileQuery,
  NodeDetails,
  RecommendationGroup,
  ScanRecord,
  Summary,
  TopFile,
  TreemapNode,
} from "./types";

export const api = {
  listDrives: () => invoke<DriveInfo[]>("list_drives"),
  startScan: (path: string) => invoke<Summary>("start_scan", { path }),
  getTreemap: (node: number | null, maxDepth = 2, maxChildren = 60) =>
    invoke<TreemapNode>("get_treemap", { node, maxDepth, maxChildren }),
  getNodeDetails: (node: number) => invoke<NodeDetails>("get_node_details", { node }),
  getRecommendations: () => invoke<RecommendationGroup[]>("get_recommendations"),
  queryFiles: (query: FileQuery) => invoke<TopFile[]>("query_files", { query }),
  getScanHistory: (root: string | null, limit = 20) =>
    invoke<ScanRecord[]>("get_scan_history", { root, limit }),
  accessTimesReliable: () => invoke<boolean>("access_times_reliable"),
  getApps: () => invoke<AppInfo[]>("get_apps"),
  exportCsv: () => invoke<string>("export_csv"),
  openInExplorer: (path: string) => invoke<void>("open_in_explorer", { path }),
};
