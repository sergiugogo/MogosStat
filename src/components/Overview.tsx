import { useMemo } from "react";
import type { AppInfo, RecommendationGroup, ScanRecord, Summary } from "../types";
import {
  formatBytes,
  formatCount,
  formatPercent,
  splitBytes,
} from "../format";
import { bucketize } from "../lib/quickclean";
import { CompositionBar, Empty, RiskChip, Tile } from "./ui";

interface Props {
  summary: Summary | null;
  groups: RecommendationGroup[];
  apps: AppInfo[];
  previousScan: ScanRecord | null;
  scanning: boolean;
  onScan: () => void;
  onGoto: (view: "quickclean" | "review" | "map" | "files") => void;
}

/**
 * The landing view. Everything else in the app answers "what is on my disk";
 * this one answers "what should I do about it", which is the question a user
 * actually arrives with. It leads with the reclaimable figure, shows how the
 * scan divides by risk, and lists the largest concrete opportunities.
 */
export default function Overview({
  summary,
  groups,
  apps,
  previousScan,
  scanning,
  onScan,
  onGoto,
}: Props) {
  const buckets = useMemo(() => bucketize(groups, apps), [groups, apps]);
  const safeTotal = useMemo(
    () => buckets.reduce((sum, b) => sum + b.totalSize, 0),
    [buckets],
  );
  const reviewTotal = useMemo(
    () =>
      groups
        .filter((g) => g.classification === "caution")
        .reduce((sum, g) => sum + g.total_size, 0),
    [groups],
  );

  if (!summary) {
    return (
      <Empty title="Nothing scanned yet">
        <p>
          Pick a drive or folder above and start a scan. Mogo's Stat maps every
          file, works out which application owns it, and tells you what is safe
          to remove and why.
        </p>
        <p className="muted" style={{ marginTop: "0.75rem" }}>
          Nothing is ever deleted outright. Cleaning moves files to quarantine
          first, where they stay restorable.
        </p>
        <div style={{ marginTop: "1.5rem" }}>
          <button className="btn btn-lg" onClick={onScan} disabled={scanning}>
            {scanning ? "Scanning..." : "Start a scan"}
          </button>
        </div>
      </Empty>
    );
  }

  const delta = previousScan ? summary.total_size - previousScan.total_size : null;
  // bucketize orders by category for the Quick Clean list; here the question
  // is "where is the most space", so re-sort by size.
  const biggest = [...buckets].sort((a, b) => b.totalSize - a.totalSize).slice(0, 5);
  const maxBucket = Math.max(...biggest.map((b) => b.totalSize), 1);

  return (
    <>
      <section className="hero">
        <span className="eyebrow">Reclaimable right now</span>
        <div className="hero-figure">
          {splitBytes(safeTotal).value}
          <span className="unit">{splitBytes(safeTotal).unit}</span>
        </div>
        <p className="hero-lede">
          {safeTotal > 0 ? (
            <>
              of verified-safe caches, temporary files and build leftovers on{" "}
              <strong>{summary.root_path}</strong>. Everything goes to
              quarantine first and stays restorable.
            </>
          ) : (
            <>
              Nothing on <strong>{summary.root_path}</strong> is classified safe
              to remove. Unmatched files are always kept, so a clean result here
              is the expected outcome on a tidy drive.
            </>
          )}
        </p>
        <div className="hero-actions">
          <button
            className="btn btn-lg"
            disabled={safeTotal === 0}
            onClick={() => onGoto("quickclean")}
          >
            Review and clean
          </button>
          {reviewTotal > 0 && (
            <button className="btn btn-quiet btn-lg" onClick={() => onGoto("review")}>
              {formatBytes(reviewTotal)} needs a closer look
            </button>
          )}
        </div>
      </section>

      <section className="card">
        <div className="card-head">
          <h2 className="card-title">How {summary.root_path} divides</h2>
          <span className="card-note">
            {formatBytes(summary.total_size)} across{" "}
            {formatCount(summary.total_files)} files
          </span>
        </div>
        <CompositionBar summary={summary} onSelect={() => onGoto("files")} />
      </section>

      <div className="tiles">
        <Tile
          label="Scanned"
          value={formatBytes(summary.total_size)}
          note={`${formatCount(summary.total_files)} files, ${formatCount(summary.total_dirs)} folders`}
        />
        <Tile
          label="Safe"
          value={formatBytes(summary.safe_size)}
          note={`${formatPercent(summary.safe_size, summary.total_size)} of the scan`}
        />
        <Tile
          label="Kept"
          value={formatBytes(summary.keep_size + summary.unknown_size)}
          note="Protected or unrecognised"
        />
        {delta !== null ? (
          <Tile
            label="Since last scan"
            value={`${delta >= 0 ? "+" : "-"}${formatBytes(Math.abs(delta))}`}
            note={new Date(previousScan!.started_at * 1000).toLocaleDateString()}
            trend={delta >= 0 ? "up" : "down"}
          />
        ) : (
          <Tile
            label="Scan time"
            value={`${(summary.duration_ms / 1000).toFixed(1)}s`}
            note={
              summary.issue_count > 0
                ? `${formatCount(summary.issue_count)} unreadable`
                : "No unreadable paths"
            }
          />
        )}
      </div>

      {biggest.length > 0 && (
        <section className="card">
          <div className="card-head">
            <h2 className="card-title">Biggest opportunities</h2>
            <button
              className="btn btn-quiet btn-sm pushed"
              onClick={() => onGoto("quickclean")}
            >
              {buckets.length > biggest.length
                ? `See all ${buckets.length}`
                : "Open quick clean"}
            </button>
          </div>
          <div className="opps">
            {biggest.map((bucket) => (
              <button
                key={bucket.name}
                className="opp"
                onClick={() => onGoto("quickclean")}
              >
                <RiskChip tier="safe" short />
                <span>
                  <span className="opp-name">{bucket.name}</span>
                  <br />
                  <span className="opp-desc">
                    {formatCount(bucket.fileCount)} files across{" "}
                    {bucket.groups.length} source
                    {bucket.groups.length === 1 ? "" : "s"}
                  </span>
                </span>
                <span className="opp-bar">
                  <i style={{ width: `${(bucket.totalSize / maxBucket) * 100}%` }} />
                </span>
                <span className="opp-size">{formatBytes(bucket.totalSize)}</span>
              </button>
            ))}
          </div>
        </section>
      )}
    </>
  );
}
