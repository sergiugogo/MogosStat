import type { AppInfo } from "../types";

interface Props {
  apps: AppInfo[];
}

export default function AppsView({ apps }: Props) {
  const sorted = [...apps].sort(
    (a, b) => Number(b.installed) - Number(a.installed) || a.name.localeCompare(b.name),
  );
  return (
    <div className="apps-grid">
      {sorted.map((a) => (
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
        </div>
      ))}
    </div>
  );
}
