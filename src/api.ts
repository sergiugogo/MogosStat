import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  CleanReport,
  DriveInfo,
  DuplicateSet,
  FileQuery,
  ItemOutcome,
  NodeDetails,
  PurgeSummary,
  QuarantineView,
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
  cleanNodes: (nodeIds: number[], label: string) =>
    invoke<CleanReport>("clean_nodes", { nodeIds, label }),
  getQuarantine: () => invoke<QuarantineView>("get_quarantine"),
  restoreQuarantine: (itemIds: number[]) =>
    invoke<ItemOutcome[]>("restore_quarantine", { itemIds }),
  purgeQuarantine: (itemIds: number[]) =>
    invoke<ItemOutcome[]>("purge_quarantine", { itemIds }),
  purgeExpiredQuarantine: () => invoke<PurgeSummary>("purge_expired_quarantine"),
  setGraceDays: (days: number) => invoke<void>("set_grace_days", { days }),
  findDuplicates: (minSize: number) =>
    invoke<DuplicateSet[]>("find_duplicates", { minSize }),
  updateProfiles: () => invoke<string>("update_profiles"),
  profileUpdatesAvailable: () => invoke<boolean>("profile_updates_available"),
  getSettingValue: (key: string) =>
    invoke<string | null>("get_setting_value", { key }),
  setSettingValue: (key: string, value: string) =>
    invoke<void>("set_setting_value", { key, value }),
  getApps: () => invoke<AppInfo[]>("get_apps"),
  exportCsv: () => invoke<string>("export_csv"),
  exportJson: () => invoke<string>("export_json"),
  exportHtml: () => invoke<string>("export_html"),
  openInExplorer: (path: string) => invoke<void>("open_in_explorer", { path }),
};
