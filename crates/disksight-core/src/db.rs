//! Local SQLite persistence: scan history (feeds trending/deltas) and
//! key-value settings. Everything stays on the machine; DiskSight never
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
        Ok(Self { conn })
    }

    /// In-memory database for tests.
    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Record a completed scan; returns the new row id.
    pub fn record_scan(&self, summary: &Summary, started_at: i64) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO scans (root_path, started_at, duration_ms, total_size, total_files,
                                safe_size, caution_size, keep_size, unknown_size)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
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
            })
        };
        const COLS: &str = "id, root_path, started_at, duration_ms, total_size, total_files,
                            safe_size, caution_size, keep_size, unknown_size";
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
        db.record_scan(&summary(r"C:\", 1000, 100), 1_700_000_000)
            .unwrap();
        db.record_scan(&summary(r"C:\", 1200, 150), 1_700_100_000)
            .unwrap();
        db.record_scan(&summary(r"D:\data", 500, 0), 1_700_200_000)
            .unwrap();

        let all = db.history(None, 10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].root_path, r"D:\data"); // newest first

        // Per-root filter is case-insensitive like Windows paths.
        let c = db.history(Some(r"c:\"), 10).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].total_size, 1200);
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
