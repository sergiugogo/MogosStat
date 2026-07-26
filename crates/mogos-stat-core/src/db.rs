//! Local SQLite persistence: scan history (feeds trending/deltas) and
//! key-value settings. Everything stays on the machine; Mogo's Stat never
//! phones home.

use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;

use crate::analyzer::reports::Summary;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("cannot create database directory: {0}")]
    Io(#[from] std::io::Error),
}

/// One recorded scan, newest-first in listings.
#[derive(Debug, Clone, Serialize)]
pub struct ScanRecord {
    pub id: i64,
    pub root_path: String,
    /// Unix seconds when the scan started.
    pub started_at: i64,
    pub duration_ms: i64,
    pub total_size: i64,
    pub total_files: i64,
    pub safe_size: i64,
    pub caution_size: i64,
    pub keep_size: i64,
    pub unknown_size: i64,
    /// Free/total bytes of the drive hosting the root, when known;
    /// feeds the trending chart and days-until-full prediction.
    pub free_space: Option<i64>,
    pub total_space: Option<i64>,
}

pub struct Db {
    conn: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS scans (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    root_path TEXT NOT NULL COLLATE NOCASE,
    started_at INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    total_size INTEGER NOT NULL,
    total_files INTEGER NOT NULL,
    safe_size INTEGER NOT NULL,
    caution_size INTEGER NOT NULL,
    keep_size INTEGER NOT NULL,
    unknown_size INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_scans_root ON scans(root_path, started_at);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS quarantine_batches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    label TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER,
    scan_root TEXT
);
CREATE TABLE IF NOT EXISTS quarantine_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id INTEGER NOT NULL REFERENCES quarantine_batches(id),
    original_path TEXT NOT NULL,
    quarantine_path TEXT NOT NULL,
    size INTEGER NOT NULL,
    is_dir INTEGER NOT NULL,
    mtime INTEGER,
    state TEXT NOT NULL,
    error TEXT
);
CREATE INDEX IF NOT EXISTS idx_qitems_batch ON quarantine_items(batch_id);
CREATE INDEX IF NOT EXISTS idx_qitems_state ON quarantine_items(state);
";

impl Db {
    /// Open (creating if needed) the database file, including its parent
    /// directory and schema.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, DbError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Self::migrate(&conn)?;
        Ok(Self { conn })
    }

    /// In-memory database for tests.
    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Self::migrate(&conn)?;
        Ok(Self { conn })
    }

    /// Additive migrations for databases created by older versions.
    /// ALTER TABLE ADD COLUMN fails when the column exists; that's fine.
    fn migrate(conn: &Connection) -> Result<(), DbError> {
        for statement in [
            "ALTER TABLE scans ADD COLUMN free_space INTEGER",
            "ALTER TABLE scans ADD COLUMN total_space INTEGER",
        ] {
            match conn.execute(statement, []) {
                Ok(_) => {}
                Err(e) if e.to_string().contains("duplicate column") => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    /// Record a completed scan; returns the new row id.
    pub fn record_scan(
        &self,
        summary: &Summary,
        started_at: i64,
        free_space: Option<i64>,
        total_space: Option<i64>,
    ) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO scans (root_path, started_at, duration_ms, total_size, total_files,
                                safe_size, caution_size, keep_size, unknown_size,
                                free_space, total_space)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            rusqlite::params![
                summary.root_path,
                started_at,
                summary.duration_ms as i64,
                summary.total_size as i64,
                summary.total_files as i64,
                summary.safe_size as i64,
                summary.caution_size as i64,
                summary.keep_size as i64,
                summary.unknown_size as i64,
                free_space,
                total_space,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Scan history, newest first, optionally filtered to one root path
    /// (case-insensitive, as Windows paths are).
    pub fn history(
        &self,
        root_path: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ScanRecord>, DbError> {
        let mut out = Vec::new();
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<ScanRecord> {
            Ok(ScanRecord {
                id: row.get(0)?,
                root_path: row.get(1)?,
                started_at: row.get(2)?,
                duration_ms: row.get(3)?,
                total_size: row.get(4)?,
                total_files: row.get(5)?,
                safe_size: row.get(6)?,
                caution_size: row.get(7)?,
                keep_size: row.get(8)?,
                unknown_size: row.get(9)?,
                free_space: row.get(10)?,
                total_space: row.get(11)?,
            })
        };
        const COLS: &str = "id, root_path, started_at, duration_ms, total_size, total_files,
                            safe_size, caution_size, keep_size, unknown_size,
                            free_space, total_space";
        match root_path {
            Some(root) => {
                let mut stmt = self.conn.prepare(&format!(
                    "SELECT {COLS} FROM scans WHERE root_path = ?1
                     ORDER BY started_at DESC LIMIT ?2"
                ))?;
                let rows = stmt.query_map(rusqlite::params![root, limit as i64], map_row)?;
                for r in rows {
                    out.push(r?);
                }
            }
            None => {
                let mut stmt = self.conn.prepare(&format!(
                    "SELECT {COLS} FROM scans ORDER BY started_at DESC LIMIT ?1"
                ))?;
                let rows = stmt.query_map(rusqlite::params![limit as i64], map_row)?;
                for r in rows {
                    out.push(r?);
                }
            }
        }
        Ok(out)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, DbError> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                rusqlite::params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )?;
        Ok(())
    }
}

/// A quarantine batch: one cleanup action, restorable as a unit.
#[derive(Debug, Clone, Serialize)]
pub struct QuarantineBatch {
    pub id: i64,
    pub label: String,
    pub created_at: i64,
    /// Unix seconds after which auto-purge may remove the batch;
    /// None = manual purge only.
    pub expires_at: Option<i64>,
    pub scan_root: Option<String>,
}

/// One moved path inside a batch. `state` is one of the constants in
/// `cleaner::quarantine` (quarantined / restored / purged / failed).
#[derive(Debug, Clone, Serialize)]
pub struct QuarantineItem {
    pub id: i64,
    pub batch_id: i64,
    pub original_path: String,
    pub quarantine_path: String,
    pub size: i64,
    pub is_dir: bool,
    pub mtime: Option<i64>,
    pub state: String,
    pub error: Option<String>,
}

impl Db {
    pub fn create_quarantine_batch(
        &self,
        label: &str,
        created_at: i64,
        expires_at: Option<i64>,
        scan_root: Option<&str>,
    ) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO quarantine_batches (label, created_at, expires_at, scan_root)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![label, created_at, expires_at, scan_root],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_quarantine_item(
        &self,
        batch_id: i64,
        original_path: &str,
        quarantine_path: &str,
        size: i64,
        is_dir: bool,
        mtime: Option<i64>,
        state: &str,
        error: Option<&str>,
    ) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO quarantine_items
             (batch_id, original_path, quarantine_path, size, is_dir, mtime, state, error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                batch_id,
                original_path,
                quarantine_path,
                size,
                is_dir,
                mtime,
                state,
                error
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn set_quarantine_item_state(
        &self,
        item_id: i64,
        state: &str,
        error: Option<&str>,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE quarantine_items SET state = ?2, error = ?3 WHERE id = ?1",
            rusqlite::params![item_id, state, error],
        )?;
        Ok(())
    }

    pub fn quarantine_batches(&self) -> Result<Vec<QuarantineBatch>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, label, created_at, expires_at, scan_root
             FROM quarantine_batches ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(QuarantineBatch {
                id: row.get(0)?,
                label: row.get(1)?,
                created_at: row.get(2)?,
                expires_at: row.get(3)?,
                scan_root: row.get(4)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    fn map_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuarantineItem> {
        Ok(QuarantineItem {
            id: row.get(0)?,
            batch_id: row.get(1)?,
            original_path: row.get(2)?,
            quarantine_path: row.get(3)?,
            size: row.get(4)?,
            is_dir: row.get::<_, i64>(5)? != 0,
            mtime: row.get(6)?,
            state: row.get(7)?,
            error: row.get(8)?,
        })
    }

    const ITEM_COLS: &'static str =
        "id, batch_id, original_path, quarantine_path, size, is_dir, mtime, state, error";

    pub fn quarantine_items_of_batch(&self, batch_id: i64) -> Result<Vec<QuarantineItem>, DbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {} FROM quarantine_items WHERE batch_id = ?1 ORDER BY id",
            Self::ITEM_COLS
        ))?;
        let rows = stmt.query_map(rusqlite::params![batch_id], Self::map_item)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn quarantine_items_by_ids(&self, ids: &[i64]) -> Result<Vec<QuarantineItem>, DbError> {
        let mut out = Vec::new();
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {} FROM quarantine_items WHERE id = ?1",
            Self::ITEM_COLS
        ))?;
        for &id in ids {
            if let Some(item) = stmt
                .query_map(rusqlite::params![id], Self::map_item)?
                .next()
                .transpose()?
            {
                out.push(item);
            }
        }
        Ok(out)
    }

    /// Items still on disk in quarantine whose batch has expired.
    pub fn expired_quarantine_items(&self, now: i64) -> Result<Vec<QuarantineItem>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT i.id, i.batch_id, i.original_path, i.quarantine_path, i.size,
                    i.is_dir, i.mtime, i.state, i.error
             FROM quarantine_items i
             JOIN quarantine_batches b ON b.id = i.batch_id
             WHERE i.state = 'quarantined' AND b.expires_at IS NOT NULL AND b.expires_at < ?1",
        )?;
        let rows = stmt.query_map(rusqlite::params![now], Self::map_item)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    /// Bytes currently held in quarantine (not yet purged or restored).
    pub fn quarantine_pending_total(&self) -> Result<i64, DbError> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(size), 0) FROM quarantine_items WHERE state = 'quarantined'",
            [],
            |row| row.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(root: &str, total: u64, safe: u64) -> Summary {
        Summary {
            root_path: root.into(),
            total_size: total,
            total_files: 10,
            total_dirs: 2,
            safe_size: safe,
            caution_size: 0,
            keep_size: 0,
            unknown_size: total - safe,
            issue_count: 0,
            duration_ms: 1234,
        }
    }

    #[test]
    fn records_and_lists_history_per_root() {
        let db = Db::open_in_memory().unwrap();
        db.record_scan(
            &summary(r"C:\", 1000, 100),
            1_700_000_000,
            Some(9000),
            Some(10000),
        )
        .unwrap();
        db.record_scan(
            &summary(r"C:\", 1200, 150),
            1_700_100_000,
            Some(8800),
            Some(10000),
        )
        .unwrap();
        db.record_scan(&summary(r"D:\data", 500, 0), 1_700_200_000, None, None)
            .unwrap();

        let all = db.history(None, 10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].root_path, r"D:\data"); // newest first

        // Per-root filter is case-insensitive like Windows paths.
        let c = db.history(Some(r"c:\"), 10).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].total_size, 1200);
        assert_eq!(c[0].free_space, Some(8800));
        assert_eq!(c[1].total_size, 1000);
    }

    #[test]
    fn settings_round_trip_and_overwrite() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.get_setting("theme").unwrap(), None);
        db.set_setting("theme", "dark").unwrap();
        db.set_setting("theme", "light").unwrap();
        assert_eq!(db.get_setting("theme").unwrap().as_deref(), Some("light"));
    }
}
