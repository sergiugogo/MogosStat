import { useMemo, useState } from "react";
import { api } from "../api";
import type { AppInfo, CleanReport, RecommendationGroup } from "../types";
import { bucketize } from "../lib/quickclean";
import { formatBytes, formatCount } from "../format";

interface Props {
  groups: RecommendationGroup[];
  apps: AppInfo[];
  onRescan: () => void;
}

export default function QuickClean({ groups, apps, onRescan }: Props) {
  const buckets = useMemo(() => bucketize(groups, apps), [groups, apps]);
  const total = useMemo(
    () => buckets.reduce((s, b) => s + b.totalSize, 0),
    [buckets],
  );
  const [cleaning, setCleaning] = useState(false);
  const [confirmingAll, setConfirmingAll] = useState(false);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [report, setReport] = useState<CleanReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function clean(nodes: number[], label: string) {
    setCleaning(true);
    setConfirmingAll(false);
    setError(null);
    try {
      setReport(await api.cleanNodes(nodes, label));
    } catch (e) {
      setError(String(e));
    } finally {
      setCleaning(false);
    }
  }

  if (groups.length === 0) {
    return (
      <div className="empty">
        <h2>Quick Clean</h2>
        <p>Run a scan first; the one-click categories are built from it.</p>
      </div>
    );
  }

  return (
    <>
      {report ? (
        <div className="free-banner">
          Moved <b>{formatBytes(report.moved_bytes)}</b> (
          {formatCount(report.moved_count)} item
          {report.moved_count === 1 ? "" : "s"}) to quarantine.
          {report.skipped.length > 0 &&
            ` ${report.skipped.length} skipped: ${report.skipped[0].reason}${report.skipped.length > 1 ? ", ..." : ""}`}{" "}
          Space frees when quarantine purges; sizes here are now stale.{" "}
          <button className="ghost" onClick={onRescan} disabled={cleaning}>
            Rescan
          </button>
        </div>
      ) : (
        <div className="free-banner">
          <b>{formatBytes(total)}</b> of verified-safe caches, temp files and
          logs can be cleaned with one click. Everything goes to quarantine
          first and is restorable for the whole grace period.{" "}
          {confirmingAll ? (
            <>
              <button
                className="danger"
                disabled={cleaning || total === 0}
                onClick={() =>
                  clean(
                    buckets.flatMap((b) => b.nodes),
                    "Quick Clean: all safe categories",
                  )
                }
              >
                Yes, clean {formatBytes(total)}
              </button>{" "}
              <button
                className="ghost"
                disabled={cleaning}
                onClick={() => setConfirmingAll(false)}
              >
                Cancel
              </button>
            </>
          ) : (
            <button
              disabled={cleaning || total === 0}
              onClick={() => setConfirmingAll(true)}
            >
              Clean All Safe
            </button>
          )}
        </div>
      )}
      {error && (
        <div className="filters" style={{ color: "var(--keep)" }}>
          ⚠ {error}
        </div>
      )}
      <div className="rec-list">
        {buckets.map((bucket) => (
          <div
            key={bucket.name}
            className="rec-card"
            style={{ borderLeftColor: "var(--safe)" }}
          >
            <div className="rec-head">
              <span className="rec-app">{bucket.name}</span>
              <span className="confidence">
                {formatCount(bucket.fileCount)} files ·{" "}
                {bucket.groups.length} source
                {bucket.groups.length === 1 ? "" : "s"}
              </span>
              <span className="rec-size">{formatBytes(bucket.totalSize)}</span>
            </div>
            <div className="rec-meta">
              <a
                style={{ color: "var(--accent)", cursor: "pointer" }}
                onClick={() =>
                  setExpanded(expanded === bucket.name ? null : bucket.name)
                }
              >
                {expanded === bucket.name ? "Hide details" : "Show details"}
              </a>
              {expanded === bucket.name &&
                bucket.groups.map((g, i) => (
                  <div key={i}>
                    <b>{g.app_name}</b>: {g.description} (
                    {formatBytes(g.total_size)})
                  </div>
                ))}
            </div>
            <div className="actions" style={{ marginTop: 10 }}>
              <button
                disabled={cleaning}
                onClick={() =>
                  clean(bucket.nodes, `Quick Clean: ${bucket.name}`)
                }
              >
                Clean {bucket.name.toLowerCase()}
              </button>
            </div>
          </div>
        ))}
        {buckets.length === 0 && (
          <div className="empty">
            <p>
              Nothing verified-safe found in this scan. Review-first items live
              in the Recommendations tab.
            </p>
          </div>
        )}
      </div>
    </>
  );
}
