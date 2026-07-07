import { useMemo, useState } from "react";
import type { Classification, TopFile } from "../types";
import { formatBytes, formatDate, RISK_COLORS, riskLabel } from "../format";

interface Props {
  files: TopFile[];
  onSelect: (id: number) => void;
}

type SortKey = "size" | "path" | "accessed";

export default function TopFiles({ files, onSelect }: Props) {
  const [sortKey, setSortKey] = useState<SortKey>("size");
  const [asc, setAsc] = useState(false);
  const [risk, setRisk] = useState<Classification | "all">("all");
  const [minAgeDays, setMinAgeDays] = useState(0);
  const [query, setQuery] = useState("");

  const visible = useMemo(() => {
    let list = files;
    if (risk !== "all") list = list.filter((f) => f.classification === risk);
    if (minAgeDays > 0) {
      const cutoff = Date.now() / 1000 - minAgeDays * 86400;
      list = list.filter((f) => f.accessed > 0 && f.accessed < cutoff);
    }
    if (query) {
      const q = query.toLowerCase();
      list = list.filter(
        (f) =>
          f.path.toLowerCase().includes(q) ||
          (f.app_name ?? "").toLowerCase().includes(q),
      );
    }
    const sorted = [...list].sort((a, b) => {
      let cmp = 0;
      if (sortKey === "size") cmp = a.size - b.size;
      else if (sortKey === "accessed") cmp = a.accessed - b.accessed;
      else cmp = a.path.localeCompare(b.path);
      return asc ? cmp : -cmp;
    });
    return sorted;
  }, [files, sortKey, asc, risk, minAgeDays, query]);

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
        <select value={risk} onChange={(e) => setRisk(e.target.value as Classification | "all")}>
          <option value="all">All</option>
          <option value="safe">Safe to delete</option>
          <option value="caution">Review first</option>
          <option value="keep">Keep</option>
        </select>
        Not accessed in:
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
        <span>{visible.length} files</span>
      </div>
      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              {header("Size", "size", true)}
              {header("Path", "path")}
              <th>App</th>
              <th>Risk</th>
              {header("Last accessed", "accessed")}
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
                    style={{ background: RISK_COLORS[f.classification] }}
                  >
                    {riskLabel(f.classification, false)}
                  </span>
                </td>
                <td>{formatDate(f.accessed)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  );
}
