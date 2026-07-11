import { useMemo, useState } from "react";
import { api } from "../api";
import type {
  AppInfo,
  AppUsage,
  Classification,
  CleanReport,
  RecommendationGroup,
} from "../types";
import { formatBytes, formatCount, RISK_COLORS } from "../format";

interface Props {
  groups: RecommendationGroup[];
  apps: AppInfo[];
  usage: Record<string, AppUsage>;
  onInspect: (nodeId: number) => void;
  /** Re-run the scan after a cleanup so sizes reflect reality again. */
  onRescan: () => void;
}

const LABELS: Record<Classification, string> = {
  safe: "Safe to delete",
  caution: "Review first",
  keep: "Keep",
};

export default function Recommendations({
  groups,
  apps,
  usage,
  onInspect,
  onRescan,
}: Props) {
  const installed = useMemo(
    () => new Map(apps.map((a) => [a.id, a.installed])),
    [apps],
  );
  const [filter, setFilter] = useState<Classification | "all">("all");
  const [cleaning, setCleaning] = useState(false);
  /** Group key awaiting caution-confirmation. */
  const [confirming, setConfirming] = useState<string | null>(null);
  const [report, setReport] = useState<CleanReport | null>(null);
  const [cleanError, setCleanError] = useState<string | null>(null);

  const visible = useMemo(
    () => groups.filter((g) => filter === "all" || g.classification === filter),
    [groups, filter],
  );
  const safeTotal = useMemo(
    () =>
      groups
        .filter((g) => g.classification === "safe")
        .reduce((s, g) => s + g.total_size, 0),
    [groups],
  );

  const keyOf = (g: RecommendationGroup) => `${g.app_id}::${g.pattern}`;

  async function clean(g: RecommendationGroup) {
    setCleaning(true);
    setConfirming(null);
    setCleanError(null);
    try {
      setReport(
        await api.cleanNodes(g.top_nodes, `${g.app_name}: ${g.description}`),
      );
    } catch (e) {
      setCleanError(String(e));
    } finally {
      setCleaning(false);
    }
  }

  return (
    <>
      {report ? (
        <div className="free-banner">
          Moved <b>{formatBytes(report.moved_bytes)}</b> (
          {formatCount(report.moved_count)} item
          {report.moved_count === 1 ? "" : "s"}) to quarantine.
          {report.skipped.length > 0 && (
            <>
              {" "}
              {report.skipped.length} skipped: {report.skipped[0].reason}
              {report.skipped.length > 1 ? ", ..." : ""}
            </>
          )}{" "}
          Disk space is freed when the quarantine purges. Sizes shown here are
          now stale.{" "}
          <button className="ghost" onClick={onRescan} disabled={cleaning}>
            Rescan
          </button>
        </div>
      ) : (
        <div className="free-banner">
          You could free approximately <b>{formatBytes(safeTotal)}</b> by
          removing verified-safe caches and temp files. Cleaning moves files to
          quarantine first; nothing is permanently deleted until the grace
          period passes.
        </div>
      )}
      {cleanError && (
        <div className="filters" style={{ color: "var(--keep)" }}>
          ⚠ {cleanError}
        </div>
      )}
      <div className="filters">
        Show:
        {(["all", "safe", "caution", "keep"] as const).map((f) => (
          <button
            key={f}
            className="ghost"
            style={
              filter === f
                ? { color: "var(--text)", borderColor: "var(--accent)" }
                : undefined
            }
            onClick={() => setFilter(f)}
          >
            {f === "all" ? "All" : LABELS[f]}
          </button>
        ))}
      </div>
      <div className="rec-list">
        {visible.map((g) => (
          <div
            key={keyOf(g)}
            className="rec-card"
            style={{ borderLeftColor: RISK_COLORS[g.classification] }}
          >
            <div className="rec-head">
              <span className="rec-app">{g.app_name}</span>
              <span
                className="badge"
                style={{ background: RISK_COLORS[g.classification] }}
              >
                {LABELS[g.classification]}
              </span>
              <span className="confidence">{g.confidence}</span>
              {installed.get(g.app_id) === false && (
                <span className="badge" style={{ background: "#7c5cbf" }}>
                  orphaned: app not installed
                </span>
              )}
              {usage[g.app_id] === "unused" && (
                <span className="badge" style={{ background: "var(--unknown)" }}>
                  you marked this app unused
                </span>
              )}
              <span className="rec-size">{formatBytes(g.total_size)}</span>
            </div>
            <div className="rec-desc">{g.description}</div>
            <div className="rec-meta">
              {formatCount(g.file_count)} files · category: {g.category}
              {g.typical_size ? ` · typical: ${g.typical_size}` : ""}
              {g.consequences && (
                <>
                  <br />
                  <b>If deleted:</b> {g.consequences}
                </>
              )}
              {g.regeneration && (
                <>
                  <br />
                  <b>Regenerates:</b> {g.regeneration}
                </>
              )}
              {g.top_nodes.length > 0 && (
                <>
                  <br />
                  <a
                    style={{ color: "var(--accent)", cursor: "pointer" }}
                    onClick={() => onInspect(g.top_nodes[0])}
                  >
                    Inspect location{g.top_nodes.length > 1 ? "s" : ""} →
                  </a>
                </>
              )}
            </div>
            {g.classification !== "keep" && g.top_nodes.length > 0 && (
              <div className="actions" style={{ marginTop: 10 }}>
                {g.classification === "safe" ? (
                  <button disabled={cleaning} onClick={() => clean(g)}>
                    Clean (move to quarantine)
                  </button>
                ) : confirming === keyOf(g) ? (
                  <>
                    <span style={{ fontSize: 12, color: "var(--text-dim)" }}>
                      This is review-first data. Sure?
                    </span>
                    <button
                      className="danger"
                      disabled={cleaning}
                      onClick={() => clean(g)}
                    >
                      Move to quarantine
                    </button>
                    <button
                      className="ghost"
                      disabled={cleaning}
                      onClick={() => setConfirming(null)}
                    >
                      Cancel
                    </button>
                  </>
                ) : (
                  <button
                    className="ghost"
                    disabled={cleaning}
                    onClick={() => setConfirming(keyOf(g))}
                  >
                    Clean...
                  </button>
                )}
              </div>
            )}
          </div>
        ))}
        {visible.length === 0 && (
          <div className="empty">
            <p>No matching recommendations for this scan.</p>
          </div>
        )}
      </div>
    </>
  );
}
