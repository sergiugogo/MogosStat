import { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import type { RiskFilter, TopFile } from "../types";
import { formatBytes, formatCount, formatDate, tierOf } from "../format";
import { RiskChip } from "./ui";

interface Props {
  /** Increments whenever a new scan completes; 0 = no scan yet. */
  scanKey: number;
  /** False when NTFS last-access updates are disabled on this machine. */
  reliableAccess: boolean;
  onSelect: (id: number) => void;
}

type SortKey = "size" | "path" | "age";

const PAGE = 500;

/**
 * The table view over the whole scan. It is also the accessibility fallback
 * for the treemap: every figure the map encodes with color is available here
 * as text.
 */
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

  function header(label: string, key: SortKey, extra?: "num" | "grow") {
    const active = sortKey === key;
    return (
      <th
        className={extra}
        aria-sort={active ? (asc ? "ascending" : "descending") : "none"}
        onClick={() => {
          if (active) setAsc(!asc);
          else {
            setSortKey(key);
            setAsc(key === "path");
          }
        }}
      >
        {label}
        {active ? (asc ? " ↑" : " ↓") : ""}
      </th>
    );
  }

  return (
    <>
      <div className="row">
        <label htmlFor="q" className="sr-only">
          Filter by path or application
        </label>
        <input
          id="q"
          type="search"
          placeholder="Filter by path or application"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          style={{ width: 240 }}
        />
        <span className="field">
          Risk
          <select value={risk} onChange={(e) => setRisk(e.target.value as RiskFilter)}>
            <option value="all">Any</option>
            <option value="safe">Safe to delete</option>
            <option value="caution">Review first</option>
            <option value="keep">Keep</option>
            <option value="unknown">Unknown</option>
          </select>
        </span>
        <span className="field">
          Larger than
          <select value={minSize} onChange={(e) => setMinSize(Number(e.target.value))}>
            <option value={0}>Any size</option>
            <option value={100 * 1024 * 1024}>100 MB</option>
            <option value={500 * 1024 * 1024}>500 MB</option>
            <option value={1024 * 1024 * 1024}>1 GB</option>
          </select>
        </span>
        <span className="field">
          Untouched for
          <select
            value={minAgeDays}
            onChange={(e) => setMinAgeDays(Number(e.target.value))}
          >
            <option value={0}>Any time</option>
            <option value={30}>30+ days</option>
            <option value={90}>90+ days</option>
            <option value={180}>180+ days</option>
            <option value={365}>1+ year</option>
          </select>
        </span>
        <span className="muted pushed nowrap">
          {formatCount(visible.length)} files
          {truncated ? `, largest ${PAGE} of more` : ""}
        </span>
      </div>

      {!reliableAccess && minAgeDays > 0 && (
        <p className="banner" role="status">
          <span className="banner-body">
            Last-access tracking is disabled on this system
            (NtfsDisableLastAccessUpdate), so age is measured from the modified
            date instead.
          </span>
        </p>
      )}
      {loadError && (
        <p className="banner banner-warn" role="alert">
          <span className="banner-body">File query failed: {loadError}</span>
        </p>
      )}

      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              {header("Size", "size", "num")}
              {header("Path", "path", "grow")}
              <th>Application</th>
              <th>Risk</th>
              {header(reliableAccess ? "Last accessed" : "Modified", "age")}
            </tr>
          </thead>
          <tbody>
            {visible.map((f) => (
              <tr key={f.node} onClick={() => onSelect(f.node)}>
                <td className="num">{formatBytes(f.size)}</td>
                <td className="grow" title={f.path}>
                  {f.path}
                </td>
                <td className="muted">{f.app_name ?? "none"}</td>
                <td>
                  <RiskChip tier={tierOf(f.classification, f.unknown)} short />
                </td>
                <td className="mono">{formatDate(ageOf(f))}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  );
}
