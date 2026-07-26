import { useEffect, useMemo, useState } from "react";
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
  // Profile updates only install when the build carries a signing key.
  // Reflect that up front rather than offering a button that always fails.
  const [updatesAvailable, setUpdatesAvailable] = useState(false);

  useEffect(() => {
    api
      .profileUpdatesAvailable()
      .then(setUpdatesAvailable)
      .catch(() => setUpdatesAvailable(false));
  }, []);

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
      <div className="row">
        <span className="muted">{apps.length} application profiles loaded</span>
        <button
          className="btn btn-quiet btn-sm"
          disabled={updating || !updatesAvailable}
          title={
            updatesAvailable
              ? "Download signed profile updates"
              : "This build has no profile signing key, so updates cannot be verified"
          }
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
          {updating ? "Updating" : "Update profile database"}
        </button>
        {!updatesAvailable && (
          <span className="muted">signed updates unavailable in this build</span>
        )}
        {updateStatus && <span className="muted">{updateStatus}</span>}
      </div>
      <div className="grid-cards">
        {sorted.map((a) => {
          const safe = safeByApp.get(a.id);
          return (
            <article key={a.id} className="item-card">
              <div className="item-head">
                <span className="item-title">{a.name}</span>
                <span className={`pill ${a.installed ? "on" : "off"}`}>
                  {a.installed ? "installed" : "not detected"}
                </span>
              </div>
              <p className="item-meta">
                {a.description ?? ""}
                <br />
                {a.rule_count} known path rules
                {a.category ? ` · ${a.category}` : ""}
              </p>
              <div className="field" style={{ marginTop: "0.75rem" }}>
                <label htmlFor={`use-${a.id}`}>Do you use it?</label>
                <select
                  id={`use-${a.id}`}
                  value={usage[a.id] ?? ""}
                  onChange={(e) =>
                    onUsageChange(
                      a.id,
                      e.target.value === "" ? null : (e.target.value as AppUsage),
                    )
                  }
                >
                  <option value="">No answer</option>
                  <option value="using">Yes</option>
                  <option value="unused">Not anymore</option>
                </select>
              </div>
              {safe && safe.size > 0 && (
                <div className="item-actions">
                  <button
                    className="btn btn-quiet btn-sm"
                    disabled={cleaning}
                    onClick={() => cleanCaches(a)}
                  >
                    Clean caches, {formatBytes(safe.size)}
                  </button>
                </div>
              )}
              {messages[a.id] && <p className="item-meta">{messages[a.id]}</p>}
            </article>
          );
        })}
      </div>
    </>
  );
}
