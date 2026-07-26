import { useMemo, useState } from "react";
import { api } from "../api";
import type {
  AppInfo,
  AppUsage,
  Classification,
  CleanReport,
  RecommendationGroup,
} from "../types";
import { formatBytes, formatCount, TIER_LABELS } from "../format";
import { RiskChip } from "./ui";

interface Props {
  groups: RecommendationGroup[];
  apps: AppInfo[];
  usage: Record<string, AppUsage>;
  /** Fill the detail panel without leaving this view. */
  onSelect: (nodeId: number) => void;
  /** Jump to the map focused on this group's location. */
  onInspect: (nodeId: number) => void;
  /** Re-run the scan after a cleanup so sizes reflect reality again. */
  onRescan: () => void;
}

const FILTERS: (Classification | "all")[] = ["all", "safe", "caution", "keep"];

export default function Recommendations({
  groups,
  apps,
  usage,
  onSelect,
  onInspect,
  onRescan,
}: Props) {
  const [selected, setSelected] = useState<string | null>(null);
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
      setReport(await api.cleanNodes(g.top_nodes, `${g.app_name}: ${g.description}`));
    } catch (e) {
      setCleanError(String(e));
    } finally {
      setCleaning(false);
    }
  }

  return (
    <>
      {report ? (
        <div className="banner banner-good" role="status">
          <div className="banner-body">
            Moved <strong>{formatBytes(report.moved_bytes)}</strong> in{" "}
            {formatCount(report.moved_count)} item
            {report.moved_count === 1 ? "" : "s"} to quarantine.
            {report.skipped.length > 0 && (
              <>
                {" "}
                {report.skipped.length} skipped, first reason:{" "}
                {report.skipped[0].reason}
              </>
            )}{" "}
            Space frees when quarantine purges, so the sizes below are now stale.
          </div>
          <div className="banner-actions">
            <button className="btn btn-quiet btn-sm" onClick={onRescan} disabled={cleaning}>
              Rescan
            </button>
          </div>
        </div>
      ) : (
        <div className="banner">
          <div className="banner-body">
            About <strong>{formatBytes(safeTotal)}</strong> of verified-safe
            caches and temporary files can go. Cleaning moves files to
            quarantine first; nothing is permanently deleted until the grace
            period passes.
          </div>
        </div>
      )}

      {cleanError && (
        <div className="banner banner-warn" role="alert">
          <div className="banner-body">{cleanError}</div>
        </div>
      )}

      <div className="row">
        <div className="segmented" role="group" aria-label="Filter by risk">
          {FILTERS.map((f) => (
            <button
              key={f}
              aria-pressed={filter === f}
              onClick={() => setFilter(f)}
            >
              {f === "all" ? "All" : TIER_LABELS[f]}
            </button>
          ))}
        </div>
        <span className="muted pushed">
          {visible.length} group{visible.length === 1 ? "" : "s"}
        </span>
      </div>

      <div className="scroll-list">
        {visible.map((g) => {
          const selectable = g.top_nodes.length > 0;
          // Clicking anywhere on the card fills the detail panel. The title is
          // a real button so the same action is reachable by keyboard without
          // nesting interactive elements inside an interactive container.
          const select = () => {
            if (!selectable) return;
            setSelected(keyOf(g));
            onSelect(g.top_nodes[0]);
          };
          return (
          <article
            key={keyOf(g)}
            className="item-card"
            data-tier={g.classification}
            data-selectable={selectable}
            data-selected={selected === keyOf(g)}
            onClick={select}
          >
            <div className="item-head">
              {selectable ? (
                <button className="item-title as-text" onClick={select}>
                  {g.app_name}
                </button>
              ) : (
                <span className="item-title">{g.app_name}</span>
              )}
              <RiskChip tier={g.classification} short />
              <span className="confidence">{g.confidence}</span>
              {installed.get(g.app_id) === false && (
                <span className="confidence">app not installed</span>
              )}
              {usage[g.app_id] === "unused" && (
                <span className="confidence">marked unused</span>
              )}
              <span className="item-size">{formatBytes(g.total_size)}</span>
            </div>
            <p className="item-desc">{g.description}</p>
            <div className="item-meta">
              {formatCount(g.file_count)} files · {g.category}
              {g.typical_size ? ` · typically ${g.typical_size}` : ""}
              {g.consequences && (
                <>
                  <br />
                  <strong>If deleted:</strong> {g.consequences}
                </>
              )}
              {g.regeneration && (
                <>
                  <br />
                  <strong>Comes back:</strong> {g.regeneration}
                </>
              )}
            </div>
            {/* Actions live inside the clickable card, so they stop the event
                rather than also re-selecting it. */}
            <div className="item-actions" onClick={(e) => e.stopPropagation()}>
              {g.top_nodes.length > 0 && (
                <button
                  className="btn btn-quiet btn-sm"
                  onClick={() => onInspect(g.top_nodes[0])}
                >
                  Show on map
                </button>
              )}
              {g.classification !== "keep" && g.top_nodes.length > 0 && (
                <>
                  {g.classification === "safe" ? (
                    <button
                      className="btn btn-sm"
                      disabled={cleaning}
                      onClick={() => clean(g)}
                    >
                      Move to quarantine
                    </button>
                  ) : confirming === keyOf(g) ? (
                    <>
                      <span className="muted" style={{ fontSize: "0.8125rem" }}>
                        This is review-first data. Continue?
                      </span>
                      <button
                        className="btn btn-danger btn-sm"
                        disabled={cleaning}
                        onClick={() => clean(g)}
                      >
                        Yes, quarantine it
                      </button>
                      <button
                        className="btn btn-quiet btn-sm"
                        disabled={cleaning}
                        onClick={() => setConfirming(null)}
                      >
                        Cancel
                      </button>
                    </>
                  ) : (
                    <button
                      className="btn btn-quiet btn-sm"
                      disabled={cleaning}
                      onClick={() => setConfirming(keyOf(g))}
                    >
                      Clean
                    </button>
                  )}
                </>
              )}
            </div>
          </article>
          );
        })}
        {visible.length === 0 && (
          <p className="muted">No matching recommendations for this scan.</p>
        )}
      </div>
    </>
  );
}
