import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import type { BatchView, QuarantineView } from "../types";
import { formatBytes, formatDate } from "../format";
import { Empty } from "./ui";

const STATE_LABELS: Record<string, string> = {
  quarantined: "in quarantine",
  restored: "restored",
  purged: "deleted",
  failed: "failed",
};

export default function Quarantine() {
  const [view, setView] = useState<QuarantineView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  /** Batch id awaiting permanent-delete confirmation. */
  const [confirmPurge, setConfirmPurge] = useState<number | null>(null);
  const [expanded, setExpanded] = useState<number | null>(null);

  const refresh = useCallback(() => {
    api
      .getQuarantine()
      .then((v) => {
        setView(v);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  async function run(action: () => Promise<unknown>, doneNotice?: string) {
    setBusy(true);
    setError(null);
    try {
      await action();
      if (doneNotice) setNotice(doneNotice);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      setConfirmPurge(null);
      refresh();
    }
  }

  const pendingIds = (b: BatchView) =>
    b.items.filter((i) => i.state === "quarantined").map((i) => i.id);

  async function restoreBatch(b: BatchView) {
    await run(async () => {
      const outcomes = await api.restoreQuarantine(pendingIds(b));
      const failed = outcomes.filter((o) => !o.ok);
      setNotice(
        failed.length === 0
          ? `Restored ${outcomes.length} item${outcomes.length === 1 ? "" : "s"} to the original locations.`
          : `Restored ${outcomes.length - failed.length}; ${failed.length} failed. First reason: ${failed[0].error}`,
      );
    });
  }

  async function purgeBatch(b: BatchView) {
    await run(
      () => api.purgeQuarantine(pendingIds(b)),
      "Deleted permanently. That disk space is now free.",
    );
  }

  if (!view) {
    return (
      <Empty title={error ? "Quarantine unavailable" : "Loading quarantine"}>
        <p>{error ?? "Reading the quarantine manifest."}</p>
      </Empty>
    );
  }

  return (
    <>
      <div className="banner">
        <div className="banner-body">
          <strong>{formatBytes(view.pending_total)}</strong> is waiting in
          quarantine. Quarantined files still occupy disk space. It is freed
          when they are deleted permanently, either automatically after the
          grace period or manually here. Restoring puts them back exactly where
          they were.
        </div>
      </div>

      <div className="row">
        <span className="field">
          <label htmlFor="grace">Grace period</label>
          <select
            id="grace"
            value={view.grace_days}
            disabled={busy}
            onChange={(e) => run(() => api.setGraceDays(Number(e.target.value)))}
          >
            <option value={7}>7 days</option>
            <option value={14}>14 days</option>
            <option value={30}>30 days</option>
            <option value={0}>Manual only</option>
          </select>
        </span>
        <span className="muted">applies to new cleanups</span>
        <button
          className="btn btn-quiet btn-sm"
          disabled={busy}
          onClick={() =>
            run(async () => {
              const s = await api.purgeExpiredQuarantine();
              setNotice(
                s.purged_count > 0
                  ? `Purged ${s.purged_count} expired item${s.purged_count === 1 ? "" : "s"}, freeing ${formatBytes(s.purged_bytes)}.`
                  : "Nothing has expired yet.",
              );
            })
          }
        >
          Purge expired now
        </button>
      </div>

      {notice && (
        <div className="banner banner-good" role="status">
          <div className="banner-body">{notice}</div>
        </div>
      )}
      {error && (
        <div className="banner banner-warn" role="alert">
          <div className="banner-body">{error}</div>
        </div>
      )}

      <div className="scroll-list">
        {view.batches.map((b) => {
          const pending = pendingIds(b).length;
          const open = expanded === b.batch.id;
          return (
            <article key={b.batch.id} className="item-card">
              <div className="item-head">
                <span className="item-title">{b.batch.label}</span>
                <span className="confidence">
                  {formatDate(b.batch.created_at)}
                </span>
                <span className="muted" style={{ fontSize: "0.8125rem" }}>
                  {b.batch.expires_at
                    ? `auto-deletes ${formatDate(b.batch.expires_at)}`
                    : "kept until you delete it"}
                </span>
                <span className="item-size">{formatBytes(b.pending_bytes)}</span>
              </div>
              <div className="item-meta">
                {pending} of {b.items.length} item
                {b.items.length === 1 ? "" : "s"} still held
                {open && (
                  <div style={{ marginTop: "0.5rem" }}>
                    {b.items.map((item) => (
                      <div key={item.id}>
                        <strong>{STATE_LABELS[item.state] ?? item.state}</strong>{" "}
                        {item.original_path} ({formatBytes(item.size)})
                        {item.error ? `: ${item.error}` : ""}
                      </div>
                    ))}
                  </div>
                )}
              </div>
              <div className="item-actions">
                <button
                  className="btn btn-quiet btn-sm"
                  onClick={() => setExpanded(open ? null : b.batch.id)}
                >
                  {open ? "Hide contents" : "Show contents"}
                </button>
                {pending > 0 && (
                  <>
                    <button
                      className="btn btn-quiet btn-sm"
                      disabled={busy}
                      onClick={() => restoreBatch(b)}
                    >
                      Restore everything
                    </button>
                    {confirmPurge === b.batch.id ? (
                      <>
                        <button
                          className="btn btn-danger btn-sm"
                          disabled={busy}
                          onClick={() => purgeBatch(b)}
                        >
                          Yes, delete {formatBytes(b.pending_bytes)} forever
                        </button>
                        <button
                          className="btn btn-quiet btn-sm"
                          disabled={busy}
                          onClick={() => setConfirmPurge(null)}
                        >
                          Cancel
                        </button>
                      </>
                    ) : (
                      <button
                        className="btn btn-quiet btn-sm"
                        disabled={busy}
                        onClick={() => setConfirmPurge(b.batch.id)}
                      >
                        Delete permanently
                      </button>
                    )}
                  </>
                )}
              </div>
            </article>
          );
        })}
        {view.batches.length === 0 && (
          <Empty title="Quarantine is empty">
            <p>
              Cleaned files land here first and stay restorable for the whole
              grace period. Nothing is ever deleted without passing through
              this step.
            </p>
          </Empty>
        )}
      </div>
    </>
  );
}
