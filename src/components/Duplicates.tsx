import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { DuplicateProgress, DuplicateSet } from "../types";
import { formatBytes, formatCount } from "../format";
import { Empty } from "./ui";

interface Props {
  /** Whether a scan is loaded (duplicates search needs one). */
  hasScan: boolean;
}

export default function Duplicates({ hasScan }: Props) {
  const [minSize, setMinSize] = useState(1024 * 1024);
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<DuplicateProgress | null>(null);
  const [sets, setSets] = useState<DuplicateSet[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const unlisten = listen<DuplicateProgress>("dup-progress", (e) =>
      setProgress(e.payload),
    );
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  async function run() {
    setRunning(true);
    setError(null);
    setProgress(null);
    try {
      setSets(await api.findDuplicates(minSize));
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
      setProgress(null);
    }
  }

  const wastedTotal = (sets ?? []).reduce((s, d) => s + d.wasted, 0);

  return (
    <>
      <div className="row">
        <span className="field">
          <label htmlFor="dup-min">Minimum file size</label>
          <select
            id="dup-min"
            value={minSize}
            disabled={running}
            onChange={(e) => setMinSize(Number(e.target.value))}
          >
            <option value={1024 * 1024}>1 MB</option>
            <option value={10 * 1024 * 1024}>10 MB</option>
            <option value={100 * 1024 * 1024}>100 MB</option>
          </select>
        </span>
        <button className="btn btn-sm" onClick={run} disabled={running || !hasScan}>
          {running ? "Comparing" : "Find duplicates"}
        </button>
        {running && progress && (
          <span className="progress-line">
            <span className="spinner" />
            hashed {formatCount(progress.hashed)} of {formatCount(progress.total)}
          </span>
        )}
        {!hasScan && <span className="muted">Run a scan first.</span>}
      </div>

      {error && (
        <div className="banner banner-warn" role="alert">
          <div className="banner-body">{error}</div>
        </div>
      )}

      {sets !== null && sets.length > 0 && (
        <div className="banner">
          <div className="banner-body">
            <strong>{formatBytes(wastedTotal)}</strong> wasted across{" "}
            {formatCount(sets.length)} duplicate set
            {sets.length === 1 ? "" : "s"}, confirmed by SHA-256. The first copy
            in each set is the suggested keeper; remove the others in Explorer
            for now.
          </div>
        </div>
      )}

      <div className="scroll-list">
        {(sets ?? []).map((set) => (
          <article key={set.sha256} className="item-card" data-tier="caution">
            <div className="item-head">
              <span className="item-title">
                {set.files.length} identical copies of {formatBytes(set.size)}
              </span>
              <span className="item-size">{formatBytes(set.wasted)} wasted</span>
            </div>
            <div className="item-meta">
              {set.files.map((f, i) => (
                <div key={f.node}>
                  <span className="confidence">{i === 0 ? "keep" : "copy"}</span>{" "}
                  {f.path}{" "}
                  <button
                    className="btn btn-quiet btn-sm"
                    onClick={() => api.openInExplorer(f.path).catch(() => undefined)}
                  >
                    Show
                  </button>
                </div>
              ))}
            </div>
          </article>
        ))}
        {sets !== null && sets.length === 0 && (
          <Empty title="No duplicates found">
            <p>
              Nothing above {formatBytes(minSize)} has an identical twin. Try a
              smaller threshold to widen the search.
            </p>
          </Empty>
        )}
        {sets === null && !running && hasScan && (
          <Empty title="Find duplicate files">
            <p>
              Candidates are matched by size, then confirmed byte-for-byte with
              SHA-256, so a match is never a guess.
            </p>
          </Empty>
        )}
      </div>
    </>
  );
}
