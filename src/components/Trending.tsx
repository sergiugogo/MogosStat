import { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import type { ScanRecord } from "../types";
import { formatBytes, formatDate } from "../format";

interface Props {
  /** Root of the current scan, preselected when present. */
  currentRoot: string | null;
}

/** Least-squares slope in bytes per day over (unix seconds, bytes) points. */
export function slopePerDay(points: [number, number][]): number | null {
  if (points.length < 2) return null;
  const n = points.length;
  const xs = points.map(([t]) => t / 86400);
  const ys = points.map(([, v]) => v);
  const mx = xs.reduce((a, b) => a + b, 0) / n;
  const my = ys.reduce((a, b) => a + b, 0) / n;
  let num = 0;
  let den = 0;
  for (let i = 0; i < n; i++) {
    num += (xs[i] - mx) * (ys[i] - my);
    den += (xs[i] - mx) ** 2;
  }
  return den === 0 ? null : num / den;
}

const W = 760;
const H = 220;
const PAD_L = 70;
const PAD_B = 24;

export default function Trending({ currentRoot }: Props) {
  const [records, setRecords] = useState<ScanRecord[]>([]);
  const [root, setRoot] = useState<string | null>(currentRoot);
  const [thresholdGb, setThresholdGb] = useState("");
  const [trayMonitor, setTrayMonitor] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    api.getScanHistory(null, 500).then((all) => {
      setRecords(all);
      if (!root && all.length > 0) setRoot(all[0].root_path);
    });
    api
      .getSettingValue("low_space_threshold_gb")
      .then((v) => v && setThresholdGb(v))
      .catch(() => undefined);
    api
      .getSettingValue("tray_monitor")
      .then((v) => setTrayMonitor(v === "1"))
      .catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const roots = useMemo(
    () => [...new Set(records.map((r) => r.root_path))],
    [records],
  );
  const series = useMemo(
    () =>
      records
        .filter((r) => r.root_path.toLowerCase() === (root ?? "").toLowerCase())
        .sort((a, b) => a.started_at - b.started_at),
    [records, root],
  );

  const freePoints: [number, number][] = series
    .filter((r) => r.free_space !== null)
    .map((r) => [r.started_at, r.free_space as number]);
  const usedPoints: [number, number][] = series.map((r) => [
    r.started_at,
    r.total_size,
  ]);
  const slope = slopePerDay(freePoints);
  const lastFree = freePoints.at(-1)?.[1];
  // A slope from scans minutes apart extrapolates wildly; only predict when
  // the observations span at least a day.
  const spanSecs =
    freePoints.length >= 2
      ? freePoints[freePoints.length - 1][0] - freePoints[0][0]
      : 0;
  const spanOk = spanSecs >= 86_400;

  function polyline(points: [number, number][], max: number): string {
    if (points.length === 0 || max === 0) return "";
    const t0 = series[0]?.started_at ?? 0;
    const t1 = series.at(-1)?.started_at ?? 1;
    const span = Math.max(t1 - t0, 1);
    return points
      .map(([t, v]) => {
        const x = PAD_L + ((t - t0) / span) * (W - PAD_L - 10);
        const y = H - PAD_B - (v / max) * (H - PAD_B - 12);
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");
  }

  const maxY = Math.max(
    ...freePoints.map(([, v]) => v),
    ...usedPoints.map(([, v]) => v),
    1,
  );

  async function saveSettings(nextThreshold: string, nextTray: boolean) {
    try {
      await api.setSettingValue(
        "low_space_threshold_gb",
        nextThreshold.trim() === "" ? "0" : nextThreshold.trim(),
      );
      await api.setSettingValue("tray_monitor", nextTray ? "1" : "0");
      setNotice("Saved.");
    } catch (e) {
      setNotice(`⚠ ${String(e)}`);
    }
  }

  return (
    <>
      <div className="filters">
        Root:
        <select value={root ?? ""} onChange={(e) => setRoot(e.target.value)}>
          {roots.map((r) => (
            <option key={r} value={r}>
              {r}
            </option>
          ))}
        </select>
        <span>
          {series.length} scan{series.length === 1 ? "" : "s"} recorded
        </span>
      </div>
      {series.length < 2 ? (
        <div className="empty">
          <h2>Not enough history yet</h2>
          <p>
            Every scan is recorded automatically. Scan the same root a few
            times over days or weeks and the trend appears here.
          </p>
        </div>
      ) : (
        <>
          <div style={{ border: "1px solid var(--border)", borderRadius: 8, padding: 12 }}>
            <svg viewBox={`0 0 ${W} ${H}`} style={{ width: "100%", height: "auto" }}>
              {[0, 0.5, 1].map((f) => (
                <g key={f}>
                  <line
                    x1={PAD_L}
                    x2={W - 10}
                    y1={H - PAD_B - f * (H - PAD_B - 12)}
                    y2={H - PAD_B - f * (H - PAD_B - 12)}
                    stroke="var(--border)"
                    strokeDasharray="3 4"
                  />
                  <text
                    x={PAD_L - 6}
                    y={H - PAD_B - f * (H - PAD_B - 12) + 4}
                    textAnchor="end"
                    fontSize="10"
                    fill="var(--text-dim)"
                  >
                    {formatBytes(maxY * f)}
                  </text>
                </g>
              ))}
              <polyline
                points={polyline(usedPoints, maxY)}
                fill="none"
                stroke="var(--accent)"
                strokeWidth="2"
              />
              {freePoints.length > 1 && (
                <polyline
                  points={polyline(freePoints, maxY)}
                  fill="none"
                  stroke="var(--safe)"
                  strokeWidth="2"
                />
              )}
              <text x={PAD_L} y={H - 6} fontSize="10" fill="var(--text-dim)">
                {formatDate(series[0].started_at)}
              </text>
              <text
                x={W - 10}
                y={H - 6}
                textAnchor="end"
                fontSize="10"
                fill="var(--text-dim)"
              >
                {formatDate(series.at(-1)!.started_at)}
              </text>
            </svg>
            <div className="legend" style={{ fontSize: 12, color: "var(--text-dim)" }}>
              <span className="dot" style={{ background: "var(--accent)" }} /> scanned
              tree size{"  "}
              <span className="dot" style={{ background: "var(--safe)" }} /> drive free
              space
            </div>
          </div>
          <div className="free-banner">
            {slope === null || lastFree === undefined ? (
              <>Free-space trend needs at least two scans with drive data.</>
            ) : !spanOk ? (
              <>
                Scans so far are less than a day apart; the prediction appears
                once the history spans at least one day.
              </>
            ) : slope >= 0 ? (
              <>
                Free space is stable or growing (
                {formatBytes(Math.abs(slope))}/day). No exhaustion in sight.
              </>
            ) : (
              <>
                Free space is shrinking by <b>{formatBytes(-slope)}</b>/day. At
                this rate the drive is full in{" "}
                <b>~{Math.max(1, Math.round(lastFree / -slope))} days</b>.
              </>
            )}
          </div>
        </>
      )}
      <div className="filters" style={{ marginTop: 8 }}>
        Alert when free space drops below
        <input
          type="text"
          style={{ width: 70 }}
          value={thresholdGb}
          placeholder="10"
          onChange={(e) => setThresholdGb(e.target.value)}
        />
        GB
        <label style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <input
            type="checkbox"
            checked={trayMonitor}
            onChange={(e) => setTrayMonitor(e.target.checked)}
          />
          keep monitoring from the system tray when the window closes
        </label>
        <button
          className="ghost"
          onClick={() => saveSettings(thresholdGb, trayMonitor)}
        >
          Save
        </button>
        {notice && <span>{notice}</span>}
      </div>
    </>
  );
}
