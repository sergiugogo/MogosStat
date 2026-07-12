import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import type {
  AppInfo,
  AppUsage,
  DriveInfo,
  NodeDetails,
  RecommendationGroup,
  ScanProgress,
  ScanRecord,
  Summary,
  TreemapNode,
} from "./types";
import { formatBytes, formatCount, RISK_COLORS } from "./format";
import Treemap from "./components/Treemap";
import DetailPanel from "./components/DetailPanel";
import Recommendations from "./components/Recommendations";
import TopFiles from "./components/TopFiles";
import AppsView from "./components/AppsView";
import Quarantine from "./components/Quarantine";
import QuickClean from "./components/QuickClean";
import Duplicates from "./components/Duplicates";
import Trending from "./components/Trending";

type Tab =
  | "treemap"
  | "quickclean"
  | "files"
  | "recommendations"
  | "duplicates"
  | "trending"
  | "quarantine"
  | "apps";

export default function App() {
  const [drives, setDrives] = useState<DriveInfo[]>([]);
  const [path, setPath] = useState("");
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [tab, setTab] = useState<Tab>("treemap");
  const [treemapRoot, setTreemapRoot] = useState<TreemapNode | null>(null);
  const [breadcrumb, setBreadcrumb] = useState<[number, string][]>([]);
  const [details, setDetails] = useState<NodeDetails | null>(null);
  const [recommendations, setRecommendations] = useState<RecommendationGroup[]>([]);
  const [scanKey, setScanKey] = useState(0);
  const [reliableAccess, setReliableAccess] = useState(true);
  const [previousScan, setPreviousScan] = useState<ScanRecord | null>(null);
  const [apps, setApps] = useState<AppInfo[]>([]);
  const [usage, setUsage] = useState<Record<string, AppUsage>>({});

  useEffect(() => {
    api.listDrives().then((d) => {
      setDrives(d);
      if (d.length > 0) setPath(d[0].path);
    });
    api.getApps().then(setApps);
    api.accessTimesReliable().then(setReliableAccess);
    api
      .getSettingValue("app_usage")
      .then((v) => v && setUsage(JSON.parse(v) as Record<string, AppUsage>))
      .catch(() => undefined);
    // The one sanctioned automatic deletion: purge quarantine batches whose
    // grace period has passed, and tell the user what happened.
    api.purgeExpiredQuarantine().then((s) => {
      if (s.purged_count > 0) {
        setError(null);
        setNotice(
          `Quarantine: auto-deleted ${s.purged_count} expired item(s), freeing ${formatBytes(s.purged_bytes)}.`,
        );
      }
    });
    const unlisten = listen<ScanProgress>("scan-progress", (e) => {
      setProgress(e.payload);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  const loadTreemap = useCallback(async (node: number | null) => {
    if (node === null) {
      const tm = await api.getTreemap(null, 2, 60);
      setTreemapRoot(tm);
      setBreadcrumb([[tm.id, tm.name]]);
      return;
    }
    // One details fetch serves the breadcrumb AND the detail panel; the
    // treemap loads in parallel rather than sequentially.
    const [tm, d] = await Promise.all([
      api.getTreemap(node, 2, 60),
      api.getNodeDetails(node),
    ]);
    setTreemapRoot(tm);
    setDetails(d);
    setBreadcrumb([...d.ancestors, [d.id, d.name]]);
  }, []);

  async function startScan() {
    if (!path || scanning) return;
    setScanning(true);
    setError(null);
    setProgress(null);
    try {
      const s = await api.startScan(path);
      // The backend swapped in the new scan the moment startScan resolved;
      // bump scanKey immediately so the Files tab refetches instead of
      // serving stale node ids against the new arena. On failure the old
      // scan stays valid on both sides, so nothing is cleared.
      setSummary(s);
      setScanKey((k) => k + 1);
      setDetails(null);
      // The scan just recorded is history[0]; the one before it (if any)
      // gives the "vs last scan" delta.
      api
        .getScanHistory(s.root_path, 2)
        .then((h) => setPreviousScan(h.length > 1 ? h[1] : null))
        .catch(() => setPreviousScan(null));
      await loadTreemap(null);
      setRecommendations(await api.getRecommendations());
    } catch (e) {
      setError(String(e));
    } finally {
      setScanning(false);
      setProgress(null);
    }
  }

  const changeUsage = useCallback(
    (appId: string, value: AppUsage | null) => {
      setUsage((current) => {
        const next = { ...current };
        if (value === null) delete next[appId];
        else next[appId] = value;
        api
          .setSettingValue("app_usage", JSON.stringify(next))
          .catch((e) => setError(String(e)));
        return next;
      });
    },
    [],
  );

  const inspect = useCallback(async (id: number) => {
    try {
      setDetails(await api.getNodeDetails(id));
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const drill = useCallback(
    (id: number) => loadTreemap(id).catch((e) => setError(String(e))),
    [loadTreemap],
  );

  const inspectAndShowTreemap = useCallback(
    async (id: number) => {
      try {
        const d = await api.getNodeDetails(id);
        setDetails(d);
        const target = d.is_dir ? d.id : (d.ancestors.at(-1)?.[0] ?? null);
        const tm = await api.getTreemap(target, 2, 60);
        setTreemapRoot(tm);
        setBreadcrumb(d.is_dir ? [...d.ancestors, [d.id, d.name]] : d.ancestors);
        setTab("treemap");
      } catch (e) {
        setError(String(e));
      }
    },
    [],
  );

  return (
    <div className="app">
      <div className="topbar">
        <div className="logo">
          Disk<span>Sight</span>
        </div>
        <select
          value={drives.some((d) => d.path === path) ? path : ""}
          onChange={(e) => e.target.value && setPath(e.target.value)}
          disabled={scanning}
        >
          <option value="">Custom path…</option>
          {drives.map((d) => (
            <option key={d.path} value={d.path}>
              {d.path}, {formatBytes(d.free)} free of {formatBytes(d.total)}
            </option>
          ))}
        </select>
        <input
          className="path-input"
          type="text"
          value={path}
          onChange={(e) => setPath(e.target.value)}
          placeholder="Drive or folder to scan, e.g. C:\"
          disabled={scanning}
        />
        <button onClick={startScan} disabled={scanning || !path}>
          {scanning ? "Scanning…" : "Scan"}
        </button>
        <div className="progress">
          {scanning && progress
            ? `${formatCount(progress.entries_scanned)} entries, ${progress.current_path}`
            : error
              ? `⚠ ${error}`
              : (notice ?? "")}
        </div>
      </div>

      {summary && (
        <div className="summary-strip">
          <div className="stat">
            <b>{summary.root_path}</b>
          </div>
          <div className="stat">
            <b>{formatBytes(summary.total_size)}</b> in{" "}
            {formatCount(summary.total_files)} files
          </div>
          <div className="stat">
            <span className="dot" style={{ background: RISK_COLORS.safe }} />
            safe: <b>{formatBytes(summary.safe_size)}</b>
          </div>
          <div className="stat">
            <span className="dot" style={{ background: RISK_COLORS.caution }} />
            review: <b>{formatBytes(summary.caution_size)}</b>
          </div>
          <div className="stat">
            <span className="dot" style={{ background: RISK_COLORS.keep }} />
            keep: <b>{formatBytes(summary.keep_size)}</b>
          </div>
          <div className="stat">
            <span className="dot" style={{ background: RISK_COLORS.unknown }} />
            unknown (kept): <b>{formatBytes(summary.unknown_size)}</b>
          </div>
          {previousScan && (
            <div className="stat" title={`previous scan: ${formatBytes(previousScan.total_size)} on ${new Date(previousScan.started_at * 1000).toLocaleDateString()}`}>
              {summary.total_size >= previousScan.total_size ? "▲" : "▼"}{" "}
              <b>
                {formatBytes(Math.abs(summary.total_size - previousScan.total_size))}
              </b>{" "}
              vs last scan
            </div>
          )}
          <div className="stat" style={{ color: "var(--text-dim)" }}>
            scanned in {(summary.duration_ms / 1000).toFixed(1)}s
            {summary.issue_count > 0 ? ` · ${summary.issue_count} unreadable` : ""}
          </div>
          <div className="stat" style={{ marginLeft: "auto", gap: 6 }}>
            Export:
            {(
              [
                ["CSV", api.exportCsv],
                ["JSON", api.exportJson],
                ["Report", api.exportHtml],
              ] as const
            ).map(([label, exporter]) => (
              <button
                key={label}
                className="ghost"
                onClick={async () => {
                  try {
                    await api.openInExplorer(await exporter());
                  } catch (e) {
                    setError(String(e));
                  }
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      )}

      <div className="tabs">
        {(
          [
            ["treemap", "Treemap"],
            ["quickclean", "Quick Clean"],
            ["files", "Largest Files"],
            ["recommendations", "Recommendations"],
            ["duplicates", "Duplicates"],
            ["trending", "Trending"],
            ["quarantine", "Quarantine"],
            ["apps", "Apps"],
          ] as [Tab, string][]
        ).map(([t, label]) => (
          <button
            key={t}
            className={`tab ${tab === t ? "active" : ""}`}
            onClick={() => setTab(t)}
          >
            {label}
          </button>
        ))}
      </div>

      <div className="main">
        <div className="content">
          {tab === "treemap" &&
            (treemapRoot ? (
              <>
                <div className="breadcrumb">
                  {breadcrumb.map(([id, name], i) => (
                    <span key={id}>
                      {i > 0 && <span className="sep"> / </span>}
                      {i === breadcrumb.length - 1 ? (
                        <span>{name}</span>
                      ) : (
                        <a onClick={() => drill(id)}>{name}</a>
                      )}
                    </span>
                  ))}
                </div>
                <Treemap root={treemapRoot} onDrill={drill} onSelect={inspect} />
              </>
            ) : (
              <div className="empty">
                <h2>Welcome to DiskSight</h2>
                <p>
                  Pick a drive or folder above and hit <b>Scan</b>.<br />
                  DiskSight will map every file, identify which app owns it, and
                  tell you what is safe to delete, and why.
                </p>
                <p style={{ fontSize: 12 }}>
                  Phase 1 is completely read-only. Nothing is ever modified.
                </p>
              </div>
            ))}
          {tab === "files" && (
            <TopFiles
              scanKey={scanKey}
              reliableAccess={reliableAccess}
              onSelect={inspect}
            />
          )}
          {tab === "quickclean" && (
            <QuickClean
              groups={recommendations}
              apps={apps}
              onRescan={startScan}
            />
          )}
          {tab === "recommendations" && (
            <Recommendations
              groups={recommendations}
              apps={apps}
              usage={usage}
              onInspect={inspectAndShowTreemap}
              onRescan={startScan}
            />
          )}
          {tab === "duplicates" && <Duplicates hasScan={summary !== null} />}
          {tab === "trending" && (
            <Trending currentRoot={summary?.root_path ?? null} />
          )}
          {tab === "quarantine" && <Quarantine />}
          {tab === "apps" && (
            <AppsView
              apps={apps}
              groups={recommendations}
              usage={usage}
              onUsageChange={changeUsage}
            />
          )}
        </div>
        {(tab === "treemap" || tab === "files" || tab === "recommendations") && (
          <div className="sidebar">
            <DetailPanel details={details} onNavigate={drill} />
          </div>
        )}
      </div>
    </div>
  );
}
