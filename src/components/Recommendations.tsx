import { useMemo, useState } from "react";
import type { Classification, RecommendationGroup } from "../types";
import { formatBytes, formatCount, RISK_COLORS } from "../format";

interface Props {
  groups: RecommendationGroup[];
  onInspect: (nodeId: number) => void;
}

const LABELS: Record<Classification, string> = {
  safe: "Safe to delete",
  caution: "Review first",
  keep: "Keep",
};

export default function Recommendations({ groups, onInspect }: Props) {
  const [filter, setFilter] = useState<Classification | "all">("all");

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

  return (
    <>
      <div className="free-banner">
        You could free approximately <b>{formatBytes(safeTotal)}</b> by removing
        verified-safe caches and temp files. DiskSight Phase 1 is read-only:
        it shows you what and why, and you delete in Explorer.
      </div>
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
        {visible.map((g, i) => (
          <div
            key={`${g.app_id}-${g.pattern}-${i}`}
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
