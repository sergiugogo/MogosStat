use std::sync::{Arc, Mutex};

use disksight_core::db::Db;
use disksight_core::{ClassifiedScan, ProfileEngine, ScanResult};

/// A finished scan plus everything derived from it.
pub struct AnalyzedScan {
    pub result: ScanResult,
    pub classified: ClassifiedScan,
    /// Child adjacency list, built once and pre-sorted by size descending so
    /// treemap/navigation queries are O(children) with no per-call sort.
    pub children: Vec<Vec<u32>>,
}

pub struct AppState {
    pub engine: Arc<ProfileEngine>,
    pub scan: Mutex<Option<Arc<AnalyzedScan>>>,
    pub scanning: Mutex<bool>,
    /// Scan history + settings. None when the database could not be opened;
    /// the app still works, it just doesn't remember scans.
    pub db: Option<Mutex<Db>>,
}

impl AppState {
    pub fn new(engine: ProfileEngine, db: Option<Db>) -> Self {
        Self {
            engine: Arc::new(engine),
            scan: Mutex::new(None),
            scanning: Mutex::new(false),
            db: db.map(Mutex::new),
        }
    }

    pub fn current(&self) -> Result<Arc<AnalyzedScan>, String> {
        self.scan
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "no scan available yet".to_string())
    }
}
