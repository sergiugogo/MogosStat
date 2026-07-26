import { useEffect, useState } from "react";
import type { NodeDetails } from "../types";
import { api } from "../api";
import { formatBytes, formatCount, formatDate, tierOf } from "../format";
import { RiskChip } from "./ui";

interface Props {
  details: NodeDetails | null;
  onNavigate: (id: number) => void;
}

export default function DetailPanel({ details, onNavigate }: Props) {
  const [actionError, setActionError] = useState<string | null>(null);
  useEffect(() => setActionError(null), [details]);

  if (!details) {
    return (
      <>
        <h3>Nothing selected</h3>
        <p className="prose" style={{ fontSize: "0.8125rem" }}>
          Pick any block on the map or any row in a table to see what it is,
          which application owns it, and whether it is safe to remove.
        </p>
      </>
    );
  }

  const tier = tierOf(details.classification, details.unknown);
  return (
    <>
      <h3>{details.name}</h3>
      <div className="path">{details.path}</div>

      <div className="row" style={{ gap: "0.5rem" }}>
        <RiskChip tier={tier} />
        {details.confidence && (
          <span className="confidence">
            {details.confidence}
            {details.inherited ? " · inherited" : ""}
          </span>
        )}
      </div>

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

        <dt>What is this</dt>
        <dd>
          {details.description ??
            "This does not match any known application pattern. It may well be important, so Mogo's Stat keeps unrecognised files by default."}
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
          Modified {formatDate(details.modified)}
          <br />
          Accessed {formatDate(details.accessed)}
          <br />
          Created {formatDate(details.created)}
        </dd>

        {details.source && (
          <>
            <dt>Source</dt>
            <dd style={{ wordBreak: "break-all", fontSize: "0.6875rem" }}>
              {details.source}
            </dd>
          </>
        )}
      </dl>

      <div className="item-actions">
        <button
          className="btn btn-quiet btn-sm"
          onClick={() =>
            api.openInExplorer(details.path).catch((e) => setActionError(String(e)))
          }
        >
          Open in Explorer
        </button>
        {details.is_dir && (
          <button
            className="btn btn-quiet btn-sm"
            onClick={() => onNavigate(details.id)}
          >
            Show on map
          </button>
        )}
      </div>
      {actionError && (
        <p className="banner banner-warn" style={{ marginTop: "0.75rem" }} role="alert">
          {actionError}
        </p>
      )}
    </>
  );
}
