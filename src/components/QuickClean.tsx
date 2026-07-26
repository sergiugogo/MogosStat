import { useMemo, useState } from "react";
import { api } from "../api";
import type { AppInfo, CleanReport, RecommendationGroup } from "../types";
import { bucketize } from "../lib/quickclean";
import { formatBytes, formatCount } from "../format";
import { Empty, RiskChip } from "./ui";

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
      <Empty title="Quick clean">
        <p>Run a scan first. The one-click categories are built from it.</p>
      </Empty>
    );
  }

  const maxBucket = Math.max(...buckets.map((b) => b.totalSize), 1);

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
            Space frees when quarantine purges, so sizes here are now stale.
          </div>
          <div className="banner-actions">
            <button
              className="btn btn-quiet btn-sm"
              onClick={onRescan}
              disabled={cleaning}
            >
              Rescan
            </button>
          </div>
        </div>
      ) : (
        <div className="banner banner-good">
          <div className="banner-body">
            <strong>{formatBytes(total)}</strong> of verified-safe caches,
            temporary files and logs can be cleaned in one step. Everything goes
            to quarantine first and stays restorable for the whole grace period.
          </div>
          <div className="banner-actions">
            {confirmingAll ? (
              <>
                <button
                  className="btn btn-danger btn-sm"
                  disabled={cleaning || total === 0}
                  onClick={() =>
                    clean(
                      buckets.flatMap((b) => b.nodes),
                      "Quick clean: all safe categories",
                    )
                  }
                >
                  Yes, clean {formatBytes(total)}
                </button>
                <button
                  className="btn btn-quiet btn-sm"
                  disabled={cleaning}
                  onClick={() => setConfirmingAll(false)}
                >
                  Cancel
                </button>
              </>
            ) : (
              <button
                className="btn btn-sm"
                disabled={cleaning || total === 0}
                onClick={() => setConfirmingAll(true)}
              >
                Clean all safe
              </button>
            )}
          </div>
        </div>
      )}

      {error && (
        <div className="banner banner-warn" role="alert">
          <div className="banner-body">{error}</div>
        </div>
      )}

      <div className="scroll-list">
        {buckets.map((bucket) => (
          <article key={bucket.name} className="item-card" data-tier="safe">
            <div className="item-head">
              <span className="item-title">{bucket.name}</span>
              <RiskChip tier="safe" short />
              <span className="item-size">{formatBytes(bucket.totalSize)}</span>
            </div>
            <div className="opp-bar" style={{ margin: "0.5rem 0" }}>
              <i style={{ width: `${(bucket.totalSize / maxBucket) * 100}%` }} />
            </div>
            <div className="item-meta">
              {formatCount(bucket.fileCount)} files across {bucket.groups.length}{" "}
              source{bucket.groups.length === 1 ? "" : "s"}
              {expanded === bucket.name &&
                bucket.groups.map((g, i) => (
                  <div key={i}>
                    <strong>{g.app_name}</strong>: {g.description} (
                    {formatBytes(g.total_size)})
                  </div>
                ))}
            </div>
            <div className="item-actions">
              <button
                className="btn btn-sm"
                disabled={cleaning}
                onClick={() => clean(bucket.nodes, `Quick clean: ${bucket.name}`)}
              >
                Clean this category
              </button>
              <button
                className="btn btn-quiet btn-sm"
                onClick={() =>
                  setExpanded(expanded === bucket.name ? null : bucket.name)
                }
              >
                {expanded === bucket.name ? "Hide sources" : "Show sources"}
              </button>
            </div>
          </article>
        ))}
        {buckets.length === 0 && (
          <p className="muted">
            Nothing verified-safe in this scan. Review-first items are in
            Recommendations.
          </p>
        )}
      </div>
    </>
  );
}
