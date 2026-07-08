import { useEffect, useState } from "react";
import type { NodeDetails } from "../types";
import { api } from "../api";
import { formatBytes, formatCount, formatDate, riskColor, riskLabel } from "../format";

interface Props {
  details: NodeDetails | null;
  onNavigate: (id: number) => void;
}

export default function DetailPanel({ details, onNavigate }: Props) {
  const [actionError, setActionError] = useState<string | null>(null);
  useEffect(() => setActionError(null), [details]);
  if (!details) {
    return (
      <div className="detail">
        <h3>Nothing selected</h3>
        <p style={{ fontSize: 12.5, color: "var(--text-dim)" }}>
          Click any block in the treemap or any row in a table to see what it
          is, which app owns it, and whether it is safe to delete.
        </p>
      </div>
    );
  }

  const color = riskColor(details.classification, details.unknown);
  return (
    <div className="detail">
      <h3>{details.name}</h3>
      <div className="path">{details.path}</div>

      <span className="badge" style={{ background: color }}>
        {riskLabel(details.classification, details.unknown)}
      </span>
      {details.confidence && (
        <span className="confidence" style={{ marginLeft: 8 }}>
          {details.confidence}
          {details.inherited ? " · inherited from folder" : ""}
        </span>
      )}

      <dl>
        <dt>Size</dt>
        <dd>
          {formatBytes(details.size)}
          {details.is_dir ? ` in ${formatCount(details.file_count)} files` : ""}
        </dd>

        {details.app_name && (
          <>
            <dt>Owning application</dt>
            <dd>{details.app_name}</dd>
          </>
        )}
        {details.category && (
          <>
            <dt>Category</dt>
            <dd>{details.category}</dd>
          </>
        )}

        <dt>What is this?</dt>
        <dd>
          {details.description ??
            "These files don't match any known application pattern. They may be important, so DiskSight keeps unknown files by default."}
        </dd>

        {details.consequences && (
          <>
            <dt>If you delete it</dt>
            <dd>{details.consequences}</dd>
          </>
        )}
        {details.regeneration && (
          <>
            <dt>How it comes back</dt>
            <dd>{details.regeneration}</dd>
          </>
        )}
        {details.typical_size && (
          <>
            <dt>Typical size</dt>
            <dd>{details.typical_size}</dd>
          </>
        )}

        <dt>Timestamps</dt>
        <dd>
          Modified {formatDate(details.modified)} · Accessed {formatDate(details.accessed)}
          <br />
          Created {formatDate(details.created)}
        </dd>

        {details.source && (
          <>
            <dt>Source</dt>
            <dd style={{ wordBreak: "break-all", fontSize: 11.5 }}>{details.source}</dd>
          </>
        )}
      </dl>

      <div className="actions">
        <button
          className="ghost"
          onClick={() =>
            api.openInExplorer(details.path).catch((e) => setActionError(String(e)))
          }
        >
          Open in Explorer
        </button>
        {details.is_dir && (
          <button className="ghost" onClick={() => onNavigate(details.id)}>
            View in treemap
          </button>
        )}
      </div>
      {actionError && (
        <div style={{ color: "var(--keep)", fontSize: 12, marginTop: 8 }}>
          ⚠ {actionError}
        </div>
      )}
    </div>
  );
}
