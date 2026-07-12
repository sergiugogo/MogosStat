import { useMemo, useState } from "react";
import { api } from "../api";
import type { AppInfo, AppUsage, RecommendationGroup } from "../types";
import { formatBytes } from "../format";

interface Props {
  apps: AppInfo[];
  /** Recommendation groups from the current scan (empty before a scan). */
  groups: RecommendationGroup[];
  usage: Record<string, AppUsage>;
  onUsageChange: (appId: string, usage: AppUsage | null) => void;
}

export default function AppsView({ apps, groups, usage, onUsageChange }: Props) {
  const [messages, setMessages] = useState<Record<string, string>>({});
  const [cleaning, setCleaning] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [updating, setUpdating] = useState(false);

  /** Safe cache bytes and clean targets per app, from the current scan. */
  const safeByApp = useMemo(() => {
    const map = new Map<string, { size: number; nodes: number[] }>();
    for (const g of groups) {
      if (g.classification !== "safe") continue;
      const entry = map.get(g.app_id) ?? { size: 0, nodes: [] };
      entry.size += g.total_size;
      entry.nodes.push(...g.top_nodes);
      map.set(g.app_id, entry);
    }
    return map;
  }, [groups]);

  async function cleanCaches(app: AppInfo) {
    const target = safeByApp.get(app.id);
    if (!target) return;
    setCleaning(true);
    try {
      const report = await api.cleanNodes(
        target.nodes,
        `${app.name}: cache cleanup`,
      );
      setMessages((m) => ({
        ...m,
        [app.id]: `Moved ${formatBytes(report.moved_bytes)} to quarantine${
          report.skipped.length > 0 ? `, ${report.skipped.length} skipped` : ""
        }. Rescan to refresh sizes.`,
      }));
    } catch (e) {
      setMessages((m) => ({ ...m, [app.id]: `⚠ ${String(e)}` }));
    } finally {
      setCleaning(false);
    }
  }

  const sorted = [...apps].sort(
    (a, b) => Number(b.installed) - Number(a.installed) || a.name.localeCompare(b.name),
  );
  return (
    <>
      <div className="filters">
        {apps.length} app profiles loaded
        <button
          className="ghost"
          disabled={updating}
          onClick={async () => {
            setUpdating(true);
            try {
              setUpdateStatus(await api.updateProfiles());
            } catch (e) {
              setUpdateStatus(`⚠ ${String(e)}`);
            } finally {
              setUpdating(false);
            }
          }}
        >
          {updating ? "Updating..." : "Update profile database"}
        </button>
        {updateStatus && <span>{updateStatus}</span>}
      </div>
      <div className="apps-grid">
      {sorted.map((a) => {
        const safe = safeByApp.get(a.id);
        return (
          <div key={a.id} className="app-card">
            <div className="app-name">
              {a.name}
              <span className={`pill ${a.installed ? "on" : "off"}`}>
                {a.installed ? "installed" : "not detected"}
              </span>
            </div>
            <div className="app-desc">
              {a.description ?? ""}
              <br />
              {a.rule_count} known path rules
              {a.category ? ` · ${a.category}` : ""}
            </div>
            <div className="app-desc" style={{ marginTop: 8 }}>
              Do you use it?{" "}
              <select
                value={usage[a.id] ?? ""}
                onChange={(e) =>
                  onUsageChange(
                    a.id,
                    e.target.value === "" ? null : (e.target.value as AppUsage),
                  )
                }
              >
                <option value="">No answer</option>
                <option value="using">Yes, I use it</option>
                <option value="unused">No, not anymore</option>
              </select>
            </div>
            {safe && safe.size > 0 && (
              <div className="actions" style={{ marginTop: 10 }}>
                <button
                  className="ghost"
                  disabled={cleaning}
                  onClick={() => cleanCaches(a)}
                >
                  Clean caches ({formatBytes(safe.size)})
                </button>
              </div>
            )}
            {messages[a.id] && (
              <div className="app-desc" style={{ marginTop: 6 }}>
                {messages[a.id]}
              </div>
            )}
          </div>
        );
      })}
      </div>
    </>
  );
}
