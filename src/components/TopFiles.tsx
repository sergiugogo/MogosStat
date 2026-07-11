import { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import type { RiskFilter, TopFile } from "../types";
import { formatBytes, formatDate, riskColor, riskLabel } from "../format";

interface Props {
  /** Increments whenever a new scan completes; 0 = no scan yet. */
  scanKey: number;
  /** False when NTFS last-access updates are disabled on this machine. */
  reliableAccess: boolean;
  onSelect: (id: number) => void;
}

type SortKey = "size" | "path" | "age";

const PAGE = 500;

export default function TopFiles({ scanKey, reliableAccess, onSelect }: Props) {
  const [files, setFiles] = useState<TopFile[]>([]);
  const [truncated, setTruncated] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [sortKey, setSortKey] = useState<SortKey>("size");
  const [asc, setAsc] = useState(false);
  const [risk, setRisk] = useState<RiskFilter>("all");
  const [minAgeDays, setMinAgeDays] = useState(0);
  const [minSize, setMinSize] = useState(0);
  const [query, setQuery] = useState("");
  // Only the text input is debounced; dropdown changes fetch immediately.
  const [debouncedQuery, setDebouncedQuery] = useState("");

  useEffect(() => {
    const timer = setTimeout(() => setDebouncedQuery(query), 250);
    return () => clearTimeout(timer);
  }, [query]);

  // When access times are unreliable the backend ages by modified time, so
  // the table must show and sort by the same basis.
  const ageOf = (f: TopFile) => (reliableAccess ? f.accessed : f.modified);

  useEffect(() => {
    if (scanKey === 0) return;
    let stale = false;
    api
      .queryFiles({
        path_contains: debouncedQuery || null,
        risk,
        min_size: minSize,
        min_age_days: minAgeDays,
        age_from_modified: !reliableAccess,
        // One extra row distinguishes "exactly PAGE matches" from truncation.
        limit: PAGE + 1,
      })
      .then((res) => {
        if (stale) return;
        setTruncated(res.length > PAGE);
        setFiles(res.slice(0, PAGE));
        setLoadError(null);
      })
      .catch((e) => {
        if (!stale) setLoadError(String(e));
      });
    return () => {
      stale = true;
    };
  }, [scanKey, risk, minAgeDays, minSize, debouncedQuery, reliableAccess]);

  const visible = useMemo(() => {
    return [...files].sort((a, b) => {
      let cmp = 0;
      if (sortKey === "size") cmp = a.size - b.size;
      else if (sortKey === "age") cmp = ageOf(a) - ageOf(b);
      else cmp = a.path.localeCompare(b.path);
      return asc ? cmp : -cmp;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [files, sortKey, asc, reliableAccess]);

  function header(label: string, key: SortKey, numeric = false) {
    return (
      <th
        className={numeric ? "num" : undefined}
        onClick={() => {
          if (sortKey === key) setAsc(!asc);
          else {
            setSortKey(key);
            setAsc(key === "path");
          }
        }}
      >
        {label} {sortKey === key ? (asc ? "▲" : "▼") : ""}
      </th>
    );
  }

  return (
    <>
      <div className="filters">
        <input
          type="text"
          placeholder="Filter by path or app..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          style={{ width: 260 }}
        />
        Risk:
        <select value={risk} onChange={(e) => setRisk(e.target.value as RiskFilter)}>
          <option value="all">All</option>
          <option value="safe">Safe to delete</option>
          <option value="caution">Review first</option>
          <option value="keep">Keep</option>
          <option value="unknown">Unknown</option>
        </select>
        Larger than:
        <select value={minSize} onChange={(e) => setMinSize(Number(e.target.value))}>
          <option value={0}>Any size</option>
          <option value={100 * 1024 * 1024}>100 MB</option>
          <option value={500 * 1024 * 1024}>500 MB</option>
          <option value={1024 * 1024 * 1024}>1 GB</option>
        </select>
        Not {reliableAccess ? "accessed" : "modified"} in:
        <select value={minAgeDays} onChange={(e) => setMinAgeDays(Number(e.target.value))}>
          <option value={0}>Any time</option>
          <option value={30}>30+ days</option>
          <option value={90}>90+ days</option>
          <option value={180}>180+ days</option>
          <option value={365}>1+ year</option>
        </select>
        <span>
          {visible.length} files
          {truncated ? ` (largest ${PAGE} of more matches)` : ""}
        </span>
        {!reliableAccess && minAgeDays > 0 && (
          <span title="NtfsDisableLastAccessUpdate is set on this system">
            ⚠ last-access tracking is off; aging by modified date
          </span>
        )}
        {loadError && (
          <span style={{ color: "var(--keep)" }}>⚠ file query failed: {loadError}</span>
        )}
      </div>
      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              {header("Size", "size", true)}
              {header("Path", "path")}
              <th>App</th>
              <th>Risk</th>
              {header(reliableAccess ? "Last accessed" : "Modified", "age")}
            </tr>
          </thead>
          <tbody>
            {visible.map((f) => (
              <tr key={f.node} onClick={() => onSelect(f.node)}>
                <td className="num">{formatBytes(f.size)}</td>
                <td title={f.path}>{f.path}</td>
                <td>{f.app_name ?? "-"}</td>
                <td>
                  <span
                    className="badge"
                    style={{ background: riskColor(f.classification, f.unknown) }}
                  >
                    {riskLabel(f.classification, f.unknown)}
                  </span>
                </td>
                <td>{formatDate(ageOf(f))}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  );
}
