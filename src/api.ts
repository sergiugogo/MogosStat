import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  DriveInfo,
  NodeDetails,
  RecommendationGroup,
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
  getTopFiles: (limit = 200) => invoke<TopFile[]>("get_top_files", { limit }),
  getApps: () => invoke<AppInfo[]>("get_apps"),
  exportCsv: () => invoke<string>("export_csv"),
  openInExplorer: (path: string) => invoke<void>("open_in_explorer", { path }),
};
