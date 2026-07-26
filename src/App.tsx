import { useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import { formatBytes, formatCount } from "./format";
import Overview from "./components/Overview";
import Treemap from "./components/Treemap";
import DetailPanel from "./components/DetailPanel";
import Recommendations from "./components/Recommendations";
import TopFiles from "./components/TopFiles";
import AppsView from "./components/AppsView";
import Quarantine from "./components/Quarantine";
import QuickClean from "./components/QuickClean";
import Duplicates from "./components/Duplicates";
import Trending from "./components/Trending";

type View =
  | "overview"
  | "map"
  | "files"
  | "duplicates"
  | "quickclean"
  | "review"
  | "quarantine"
  | "trends"
  | "apps";

type Theme = "system" | "light" | "dark";

/**
 * Navigation is grouped by intent rather than listing every view as a peer.
 * A user arrives wanting to understand what is there, to reclaim space, or to
 * undo something, and the grouping names those three things instead of making
 * them guess which of eight equal tabs is the one they want.
 */
const NAV: { group: string; items: { id: View; label: string }[] }[] = [
  {
    group: "Explore",
    items: [
      { id: "map", label: "Map" },
      { id: "files", label: "Largest files" },
      { id: "duplicates", label: "Duplicates" },
    ],
  },
  {
    group: "Reclaim",
    items: [
      { id: "quickclean", label: "Quick clean" },
      { id: "review", label: "Recommendations" },
    ],
  },
  {
    group: "Manage",
    items: [
      { id: "quarantine", label: "Quarantine" },
      { id: "trends", label: "Trends" },
      { id: "apps", label: "Apps" },
    ],
  },
];

const VIEW_TITLES: Record<View, string> = {
  overview: "Overview",
  map: "Map",
  files: "Largest files",
  duplicates: "Duplicates",
  quickclean: "Quick clean",
  review: "Recommendations",
  quarantine: "Quarantine",
  trends: "Trends",
  apps: "Apps",
};

/** Views that need a scan loaded before they can show anything. */
const NEEDS_SCAN: View[] = ["map", "files", "duplicates", "quickclean", "review"];

/** Views that pair with the detail panel. */
const WITH_DETAIL: View[] = ["map", "files", "review"];

export default function App() {
  const [drives, setDrives] = useState<DriveInfo[]>([]);
  const [path, setPath] = useState("");
  const [scanning, setScanning] = useState(false);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [view, setView] = useState<View>("overview");
  const [theme, setTheme] = useState<Theme>("system");
  const [treemapRoot, setTreemapRoot] = useState<TreemapNode | null>(null);
  const [breadcrumb, setBreadcrumb] = useState<[number, string][]>([]);
  const [details, setDetails] = useState<NodeDetails | null>(null);
  const [recommendations, setRecommendations] = useState<RecommendationGroup[]>([]);
  const [scanKey, setScanKey] = useState(0);
  const [reliableAccess, setReliableAccess] = useState(true);
  const [previousScan, setPreviousScan] = useState<ScanRecord | null>(null);
  const [apps, setApps] = useState<AppInfo[]>([]);
  const [usage, setUsage] = useState<Record<string, AppUsage>>({});
  const [quarantineCount, setQuarantineCount] = useState(0);

  const pathInput = useRef<HTMLInputElement>(null);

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
    api
      .getSettingValue("theme")
      .then((v) => v && setTheme(v as Theme))
      .catch(() => undefined);
    api
      .getQuarantine()
      .then((q) =>
        setQuarantineCount(
          q.batches.reduce(
            (n, b) => n + b.items.filter((i) => i.state === "quarantined").length,
            0,
          ),
        ),
      )
      .catch(() => undefined);
    // The one sanctioned automatic deletion: purge quarantine batches whose
    // grace period has passed, and tell the user what happened.
    api.purgeExpiredQuarantine().then((s) => {
      if (s.purged_count > 0) {
        setError(null);
        setNotice(
          `Quarantine auto-deleted ${s.purged_count} expired item${
            s.purged_count === 1 ? "" : "s"
          }, freeing ${formatBytes(s.purged_bytes)}.`,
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

  // The theme toggle must beat the OS setting in both directions, so "system"
  // clears the attribute rather than stamping a value onto the root.
  useEffect(() => {
    const root = document.documentElement;
    if (theme === "system") root.removeAttribute("data-theme");
    else root.setAttribute("data-theme", theme);
  }, [theme]);

  const cycleTheme = useCallback(() => {
    setTheme((current) => {
      const next: Theme =
        current === "system" ? "light" : current === "light" ? "dark" : "system";
      api.setSettingValue("theme", next).catch(() => undefined);
      return next;
    });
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

  const startScan = useCallback(async () => {
    if (!path || scanning) return;
    setScanning(true);
    setError(null);
    setNotice(null);
    setProgress(null);
    try {
      const s = await api.startScan(path);
      // The backend swapped in the new scan the moment startScan resolved;
      // bump scanKey immediately so the Files view refetches instead of
      // serving stale node ids against the new arena. On failure the old
      // scan stays valid on both sides, so nothing is cleared.
      setSummary(s);
      setScanKey((k) => k + 1);
      setDetails(null);
      // The scan just recorded is history[0]; the one before it (if any)
      // gives the "since last scan" delta.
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
  }, [path, scanning, loadTreemap]);

  const changeUsage = useCallback((appId: string, value: AppUsage | null) => {
    setUsage((current) => {
      const next = { ...current };
      if (value === null) delete next[appId];
      else next[appId] = value;
      api
        .setSettingValue("app_usage", JSON.stringify(next))
        .catch((e) => setError(String(e)));
      return next;
    });
  }, []);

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

  const inspectAndShowMap = useCallback(async (id: number) => {
    try {
      const d = await api.getNodeDetails(id);
      setDetails(d);
      const target = d.is_dir ? d.id : (d.ancestors.at(-1)?.[0] ?? null);
      const tm = await api.getTreemap(target, 2, 60);
      setTreemapRoot(tm);
      setBreadcrumb(d.is_dir ? [...d.ancestors, [d.id, d.name]] : d.ancestors);
      setView("map");
    } catch (e) {
      setError(String(e));
    }
  }, []);

  // Number keys jump between views, but only when the user is not typing.
  useEffect(() => {
    const flat: View[] = [
      "overview",
      ...NAV.flatMap((g) => g.items.map((i) => i.id)),
    ];
    function onKey(e: KeyboardEvent) {
      const el = document.activeElement;
      if (el instanceof HTMLInputElement || el instanceof HTMLSelectElement) return;
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      const n = Number(e.key);
      if (n >= 1 && n <= flat.length) {
        const target = flat[n - 1];
        if (!(NEEDS_SCAN.includes(target) && !summary)) setView(target);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [summary]);

  const themeLabel = useMemo(
    () => ({ system: "Match system", light: "Light", dark: "Dark" })[theme],
    [theme],
  );

  const detailVisible = WITH_DETAIL.includes(view) && summary !== null;

  return (
    <div className="app">
      <nav className="rail" aria-label="Sections">
        <div className="brand">
          Mogo<span className="brand-mark">&rsquo;s</span> Stat
        </div>
        <div className="rail-scroll">
          <div className="rail-group">
            <button
              className="rail-item"
              aria-current={view === "overview" ? "page" : undefined}
              onClick={() => setView("overview")}
            >
              <span>Overview</span>
            </button>
          </div>
          {NAV.map((group) => (
            <div className="rail-group" key={group.group}>
              <div className="rail-label">{group.group}</div>
              {group.items.map((item) => {
                const locked = NEEDS_SCAN.includes(item.id) && !summary;
                return (
                  <button
                    key={item.id}
                    className="rail-item"
                    aria-current={view === item.id ? "page" : undefined}
                    disabled={locked}
                    title={locked ? "Run a scan first" : undefined}
                    onClick={() => setView(item.id)}
                  >
                    <span>{item.label}</span>
                    {item.id === "quarantine" && quarantineCount > 0 && (
                      <span className="rail-badge">{quarantineCount}</span>
                    )}
                  </button>
                );
              })}
            </div>
          ))}
        </div>
        <div className="rail-foot">
          <button className="btn btn-quiet btn-sm" onClick={cycleTheme}>
            {themeLabel}
          </button>
        </div>
      </nav>

      <div className="workspace">
        <header className="topbar">
          <h1 className="topbar-title">{VIEW_TITLES[view]}</h1>
          <div className="field">
            <label htmlFor="drive" className="sr-only">
              Drive
            </label>
            <select
              id="drive"
              value={drives.some((d) => d.path === path) ? path : ""}
              onChange={(e) => e.target.value && setPath(e.target.value)}
              disabled={scanning}
            >
              <option value="">Custom path</option>
              {drives.map((d) => (
                <option key={d.path} value={d.path}>
                  {d.path} &middot; {formatBytes(d.free)} free
                </option>
              ))}
            </select>
            <label htmlFor="path" className="sr-only">
              Path to scan
            </label>
            <input
              id="path"
              ref={pathInput}
              type="text"
              value={path}
              onChange={(e) => setPath(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && startScan()}
              placeholder="Drive or folder"
              style={{ width: 200 }}
              disabled={scanning}
            />
            <button className="btn" onClick={startScan} disabled={scanning || !path}>
              {scanning ? "Scanning" : summary ? "Rescan" : "Scan"}
            </button>
          </div>
        </header>

        {(scanning || error || notice) && (
          <div className="stack" style={{ padding: "1rem 2rem 0" }}>
            {scanning && (
              <div className="progress-line">
                <span className="spinner" />
                {progress ? (
                  <>
                    <span className="nowrap">
                      {formatCount(progress.entries_scanned)} entries
                    </span>
                    <span className="path">{progress.current_path}</span>
                  </>
                ) : (
                  <span>Starting scan</span>
                )}
              </div>
            )}
            {error && (
              <div className="banner banner-warn" role="alert">
                <div className="banner-body">{error}</div>
                <div className="banner-actions">
                  <button className="btn btn-quiet btn-sm" onClick={() => setError(null)}>
                    Dismiss
                  </button>
                </div>
              </div>
            )}
            {notice && !error && (
              <div className="banner" role="status">
                <div className="banner-body">{notice}</div>
                <div className="banner-actions">
                  <button className="btn btn-quiet btn-sm" onClick={() => setNotice(null)}>
                    Dismiss
                  </button>
                </div>
              </div>
            )}
          </div>
        )}

        <main className={`view ${view === "map" ? "view-flush" : ""}`}>
          {view === "overview" && (
            <Overview
              summary={summary}
              groups={recommendations}
              apps={apps}
              previousScan={previousScan}
              scanning={scanning}
              onScan={startScan}
              onGoto={(v) => setView(v)}
            />
          )}

          {detailVisible ? (
            <div className="view-split">
              <div className="view-main">
                {view === "map" && treemapRoot && (
                  <>
                    <div className="breadcrumb">
                      {breadcrumb.map(([id, name], i) => (
                        <span key={id}>
                          {i > 0 && <span className="sep">/</span>}
                          {i === breadcrumb.length - 1 ? (
                            <span className="current">{name}</span>
                          ) : (
                            <button onClick={() => drill(id)}>{name}</button>
                          )}
                        </span>
                      ))}
                    </div>
                    <Treemap root={treemapRoot} onDrill={drill} onSelect={inspect} />
                  </>
                )}
                {view === "files" && (
                  <TopFiles
                    scanKey={scanKey}
                    reliableAccess={reliableAccess}
                    onSelect={inspect}
                  />
                )}
                {view === "review" && (
                  <Recommendations
                    groups={recommendations}
                    apps={apps}
                    usage={usage}
                    onSelect={inspect}
                    onInspect={inspectAndShowMap}
                    onRescan={startScan}
                  />
                )}
              </div>
              <aside className="panel" aria-label="Details">
                <DetailPanel details={details} onNavigate={drill} />
              </aside>
            </div>
          ) : (
            <>
              {view === "quickclean" && (
                <QuickClean groups={recommendations} apps={apps} onRescan={startScan} />
              )}
              {view === "duplicates" && <Duplicates hasScan={summary !== null} />}
              {view === "trends" && <Trending currentRoot={summary?.root_path ?? null} />}
              {view === "quarantine" && <Quarantine />}
              {view === "apps" && (
                <AppsView
                  apps={apps}
                  groups={recommendations}
                  usage={usage}
                  onUsageChange={changeUsage}
                />
              )}
            </>
          )}
        </main>
      </div>
    </div>
  );
}
