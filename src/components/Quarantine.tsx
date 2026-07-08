import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import type { BatchView, QuarantineView } from "../types";
import { formatBytes, formatDate } from "../format";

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
          ? `Restored ${outcomes.length} item(s) to their original locations.`
          : `Restored ${outcomes.length - failed.length} item(s); ${failed.length} failed: ${failed[0].error}`,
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
      <div className="empty">
        <p>{error ? `⚠ ${error}` : "Loading quarantine..."}</p>
      </div>
    );
  }

  const graceLabel = (d: number) => (d === 0 ? "manual only" : `${d} days`);

  return (
    <>
      <div className="free-banner">
        <b>{formatBytes(view.pending_total)}</b> waiting in quarantine.
        Quarantined files still occupy disk space; it is freed when they are
        deleted permanently, automatically after the grace period or manually
        here. Restoring puts them back exactly where they were.
      </div>
      <div className="filters">
        Grace period:
        <select
          value={view.grace_days}
          disabled={busy}
          onChange={(e) =>
            run(() => api.setGraceDays(Number(e.target.value)))
          }
        >
          <option value={7}>7 days</option>
          <option value={14}>14 days</option>
          <option value={30}>30 days</option>
          <option value={0}>Manual only</option>
        </select>
        <span>(applies to new cleanups: {graceLabel(view.grace_days)})</span>
        <button
          className="ghost"
          disabled={busy}
          onClick={() =>
            run(async () => {
              const s = await api.purgeExpiredQuarantine();
              setNotice(
                s.purged_count > 0
                  ? `Purged ${s.purged_count} expired item(s), freeing ${formatBytes(s.purged_bytes)}.`
                  : "Nothing has expired yet.",
              );
            })
          }
        >
          Purge expired now
        </button>
        {notice && <span>{notice}</span>}
        {error && <span style={{ color: "var(--keep)" }}>⚠ {error}</span>}
      </div>
      <div className="rec-list">
        {view.batches.map((b) => {
          const pending = pendingIds(b).length;
          return (
            <div key={b.batch.id} className="rec-card">
              <div className="rec-head">
                <span className="rec-app">{b.batch.label}</span>
                <span className="confidence">
                  cleaned {formatDate(b.batch.created_at)}
                  {b.batch.expires_at
                    ? ` · auto-deletes ${formatDate(b.batch.expires_at)}`
                    : " · kept until you delete it"}
                </span>
                <span className="rec-size">{formatBytes(b.pending_bytes)}</span>
              </div>
              <div className="rec-meta">
                {b.items.map((item) => (
                  <div key={item.id}>
                    <b>{STATE_LABELS[item.state] ?? item.state}</b>{" "}
                    {item.original_path} ({formatBytes(item.size)})
                    {item.error ? ` ⚠ ${item.error}` : ""}
                  </div>
                ))}
              </div>
              {pending > 0 && (
                <div className="actions" style={{ marginTop: 10 }}>
                  <button
                    className="ghost"
                    disabled={busy}
                    onClick={() => restoreBatch(b)}
                  >
                    Restore
                  </button>
                  {confirmPurge === b.batch.id ? (
                    <>
                      <button
                        className="danger"
                        disabled={busy}
                        onClick={() => purgeBatch(b)}
                      >
                        Yes, delete {formatBytes(b.pending_bytes)} forever
                      </button>
                      <button
                        className="ghost"
                        disabled={busy}
                        onClick={() => setConfirmPurge(null)}
                      >
                        Cancel
                      </button>
                    </>
                  ) : (
                    <button
                      className="ghost"
                      disabled={busy}
                      onClick={() => setConfirmPurge(b.batch.id)}
                    >
                      Delete permanently...
                    </button>
                  )}
                </div>
              )}
            </div>
          );
        })}
        {view.batches.length === 0 && (
          <div className="empty">
            <h2>Quarantine is empty</h2>
            <p>
              When you clean files from the Recommendations tab they are moved
              here first, restorable for the whole grace period.
            </p>
          </div>
        )}
      </div>
    </>
  );
}
