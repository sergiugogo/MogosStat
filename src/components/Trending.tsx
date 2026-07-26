import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import type { ScanRecord } from "../types";
import { formatBytes, formatDate } from "../format";
import { Empty } from "./ui";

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
const H = 240;
const PAD_L = 74;
const PAD_R = 14;
const PAD_T = 14;
const PAD_B = 28;

/**
 * Two series on ONE shared y-scale, never two axes: both are byte counts, so
 * a second scale would invite comparing slopes that are not comparable. The
 * series take categorical slots 1 and 2 rather than the risk colors, since a
 * status color must never stand in for a series.
 */
const SERIES = {
  used: { color: "var(--series-1)", label: "Scanned tree size" },
  free: { color: "var(--series-2)", label: "Drive free space" },
};

export default function Trending({ currentRoot }: Props) {
  const [records, setRecords] = useState<ScanRecord[]>([]);
  const [root, setRoot] = useState<string | null>(currentRoot);
  const [thresholdGb, setThresholdGb] = useState("");
  const [trayMonitor, setTrayMonitor] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const svgRef = useRef<SVGSVGElement>(null);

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

  const maxY = Math.max(
    ...freePoints.map(([, v]) => v),
    ...usedPoints.map(([, v]) => v),
    1,
  );

  const t0 = series[0]?.started_at ?? 0;
  const t1 = series.at(-1)?.started_at ?? 1;
  const tSpan = Math.max(t1 - t0, 1);
  const xOf = (t: number) => PAD_L + ((t - t0) / tSpan) * (W - PAD_L - PAD_R);
  const yOf = (v: number) => H - PAD_B - (v / maxY) * (H - PAD_B - PAD_T);
  const pointsAttr = (pts: [number, number][]) =>
    pts.map(([t, v]) => `${xOf(t).toFixed(1)},${yOf(v).toFixed(1)}`).join(" ");

  function onMove(e: React.MouseEvent<SVGSVGElement>) {
    const svg = svgRef.current;
    if (!svg || series.length === 0) return;
    const rect = svg.getBoundingClientRect();
    const x = ((e.clientX - rect.left) / rect.width) * W;
    let best = 0;
    let bestDist = Infinity;
    series.forEach((r, i) => {
      const d = Math.abs(xOf(r.started_at) - x);
      if (d < bestDist) {
        bestDist = d;
        best = i;
      }
    });
    setHoverIdx(best);
  }

  async function saveSettings(nextThreshold: string, nextTray: boolean) {
    try {
      await api.setSettingValue(
        "low_space_threshold_gb",
        nextThreshold.trim() === "" ? "0" : nextThreshold.trim(),
      );
      await api.setSettingValue("tray_monitor", nextTray ? "1" : "0");
      setNotice("Saved.");
    } catch (e) {
      setNotice(String(e));
    }
  }

  const hovered = hoverIdx !== null ? series[hoverIdx] : null;

  return (
    <>
      <div className="row">
        <span className="field">
          <label htmlFor="trend-root">Root</label>
          <select
            id="trend-root"
            value={root ?? ""}
            onChange={(e) => setRoot(e.target.value)}
          >
            {roots.map((r) => (
              <option key={r} value={r}>
                {r}
              </option>
            ))}
          </select>
        </span>
        <span className="muted">
          {series.length} scan{series.length === 1 ? "" : "s"} recorded
        </span>
      </div>

      {series.length < 2 ? (
        <Empty title="Not enough history yet">
          <p>
            Every scan is recorded automatically. Scan the same root a few times
            over days or weeks and the trend appears here.
          </p>
        </Empty>
      ) : (
        <>
          <section className="card">
            <div className="card-head">
              <h2 className="card-title">Space over time</h2>
              <span className="card-note">
                {formatDate(series[0].started_at)} to{" "}
                {formatDate(series.at(-1)!.started_at)}
              </span>
            </div>
            <svg
              ref={svgRef}
              viewBox={`0 0 ${W} ${H}`}
              style={{ width: "100%", height: "auto", display: "block" }}
              role="img"
              aria-label={`Scanned tree size and drive free space for ${root} across ${series.length} scans`}
              onMouseMove={onMove}
              onMouseLeave={() => setHoverIdx(null)}
            >
              {[0, 0.5, 1].map((f) => (
                <g key={f}>
                  <line
                    x1={PAD_L}
                    x2={W - PAD_R}
                    y1={yOf(maxY * f)}
                    y2={yOf(maxY * f)}
                    stroke="var(--rule)"
                    strokeWidth="1"
                  />
                  <text
                    x={PAD_L - 8}
                    y={yOf(maxY * f) + 3.5}
                    textAnchor="end"
                    fontSize="10"
                    fill="var(--ink-3)"
                    style={{ fontVariantNumeric: "tabular-nums" }}
                  >
                    {formatBytes(maxY * f)}
                  </text>
                </g>
              ))}

              {hovered && (
                <line
                  x1={xOf(hovered.started_at)}
                  x2={xOf(hovered.started_at)}
                  y1={PAD_T}
                  y2={H - PAD_B}
                  stroke="var(--ink-3)"
                  strokeWidth="1"
                  strokeDasharray="3 3"
                />
              )}

              <polyline
                points={pointsAttr(usedPoints)}
                fill="none"
                stroke={SERIES.used.color}
                strokeWidth="2"
                strokeLinejoin="round"
                strokeLinecap="round"
              />
              {freePoints.length > 1 && (
                <polyline
                  points={pointsAttr(freePoints)}
                  fill="none"
                  stroke={SERIES.free.color}
                  strokeWidth="2"
                  strokeLinejoin="round"
                  strokeLinecap="round"
                />
              )}

              {hovered && (
                <>
                  <circle
                    cx={xOf(hovered.started_at)}
                    cy={yOf(hovered.total_size)}
                    r="4.5"
                    fill={SERIES.used.color}
                    stroke="var(--surface)"
                    strokeWidth="2"
                  />
                  {hovered.free_space !== null && (
                    <circle
                      cx={xOf(hovered.started_at)}
                      cy={yOf(hovered.free_space)}
                      r="4.5"
                      fill={SERIES.free.color}
                      stroke="var(--surface)"
                      strokeWidth="2"
                    />
                  )}
                </>
              )}

              <text x={PAD_L} y={H - 8} fontSize="10" fill="var(--ink-3)">
                {formatDate(series[0].started_at)}
              </text>
              <text
                x={W - PAD_R}
                y={H - 8}
                textAnchor="end"
                fontSize="10"
                fill="var(--ink-3)"
              >
                {formatDate(series.at(-1)!.started_at)}
              </text>
            </svg>

            <div className="comp-legend" style={{ marginTop: "0.75rem" }}>
              <span className="legend-item">
                <span
                  className="glyph"
                  style={{ background: SERIES.used.color, borderRadius: "50%" }}
                  aria-hidden="true"
                />
                <span className="legend-name">{SERIES.used.label}</span>
                {hovered && (
                  <span className="legend-value">
                    {formatBytes(hovered.total_size)}
                  </span>
                )}
              </span>
              <span className="legend-item">
                <span
                  className="glyph"
                  style={{ background: SERIES.free.color, borderRadius: "50%" }}
                  aria-hidden="true"
                />
                <span className="legend-name">{SERIES.free.label}</span>
                {hovered && hovered.free_space !== null && (
                  <span className="legend-value">
                    {formatBytes(hovered.free_space)}
                  </span>
                )}
              </span>
              <span className="legend-pct pushed">
                {hovered ? formatDate(hovered.started_at) : "Hover for values"}
              </span>
            </div>
          </section>

          <div className="banner">
            <div className="banner-body">
              {slope === null || lastFree === undefined ? (
                <>The free-space trend needs at least two scans with drive data.</>
              ) : !spanOk ? (
                <>
                  Scans so far are less than a day apart. The prediction appears
                  once the history spans at least one day.
                </>
              ) : slope >= 0 ? (
                <>
                  Free space is stable or growing, about{" "}
                  <strong>{formatBytes(Math.abs(slope))}</strong> per day. No
                  exhaustion in sight.
                </>
              ) : (
                <>
                  Free space is shrinking by{" "}
                  <strong>{formatBytes(-slope)}</strong> per day. At this rate
                  the drive fills in about{" "}
                  <strong>
                    {Math.max(1, Math.round(lastFree / -slope))} days
                  </strong>
                  .
                </>
              )}
            </div>
          </div>
        </>
      )}

      <section className="card">
        <div className="card-head">
          <h2 className="card-title">Low space alerts</h2>
        </div>
        <div className="row">
          <span className="field">
            <label htmlFor="threshold">Alert below</label>
            <input
              id="threshold"
              type="text"
              style={{ width: 64 }}
              value={thresholdGb}
              placeholder="10"
              onChange={(e) => setThresholdGb(e.target.value)}
            />
            GB free
          </span>
          <label className="field">
            <input
              type="checkbox"
              checked={trayMonitor}
              onChange={(e) => setTrayMonitor(e.target.checked)}
            />
            Keep monitoring from the tray when the window closes
          </label>
          <button
            className="btn btn-quiet btn-sm"
            onClick={() => saveSettings(thresholdGb, trayMonitor)}
          >
            Save
          </button>
          {notice && <span className="muted">{notice}</span>}
        </div>
      </section>
    </>
  );
}
