import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { DuplicateProgress, DuplicateSet } from "../types";
import { formatBytes, formatCount } from "../format";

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
      <div className="filters">
        Minimum file size:
        <select
          value={minSize}
          disabled={running}
          onChange={(e) => setMinSize(Number(e.target.value))}
        >
          <option value={1024 * 1024}>1 MB</option>
          <option value={10 * 1024 * 1024}>10 MB</option>
          <option value={100 * 1024 * 1024}>100 MB</option>
        </select>
        <button onClick={run} disabled={running || !hasScan}>
          {running ? "Comparing..." : "Find duplicates"}
        </button>
        {running && progress && (
          <span>
            hashed {formatCount(progress.hashed)} of{" "}
            {formatCount(progress.total)} samples
          </span>
        )}
        {error && <span style={{ color: "var(--keep)" }}>⚠ {error}</span>}
        {!hasScan && <span>Run a scan first.</span>}
      </div>
      {sets !== null && (
        <div className="free-banner">
          {sets.length === 0 ? (
            <>No confirmed duplicates at this size threshold.</>
          ) : (
            <>
              <b>{formatBytes(wastedTotal)}</b> wasted across{" "}
              {formatCount(sets.length)} duplicate set
              {sets.length === 1 ? "" : "s"} (SHA-256 confirmed). The first
              copy in each set is the suggested keeper; remove the others
              manually in Explorer for now.
            </>
          )}
        </div>
      )}
      <div className="rec-list">
        {(sets ?? []).map((set) => (
          <div
            key={set.sha256}
            className="rec-card"
            style={{ borderLeftColor: "var(--caution)" }}
          >
            <div className="rec-head">
              <span className="rec-app">
                {set.files.length} identical copies × {formatBytes(set.size)}
              </span>
              <span className="rec-size">
                {formatBytes(set.wasted)} wasted
              </span>
            </div>
            <div className="rec-meta">
              {set.files.map((f, i) => (
                <div key={f.node}>
                  {i === 0 ? (
                    <span
                      className="badge"
                      style={{ background: "var(--safe)", marginRight: 6 }}
                    >
                      keep
                    </span>
                  ) : (
                    <span
                      className="badge"
                      style={{ background: "var(--unknown)", marginRight: 6 }}
                    >
                      copy
                    </span>
                  )}
                  {f.path}{" "}
                  <a
                    style={{ color: "var(--accent)", cursor: "pointer" }}
                    onClick={() =>
                      api.openInExplorer(f.path).catch(() => undefined)
                    }
                  >
                    show
                  </a>
                </div>
              ))}
            </div>
          </div>
        ))}
      </div>
    </>
  );
}
