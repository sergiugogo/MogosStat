use std::sync::{Arc, Mutex};

use disksight_core::{ClassifiedScan, ProfileEngine, ScanResult};

/// A finished scan plus everything derived from it.
pub struct AnalyzedScan {
    pub result: ScanResult,
    pub classified: ClassifiedScan,
    /// Child adjacency list, built once so treemap/navigation queries are O(children).
    pub children: Vec<Vec<u32>>,
}

pub struct AppState {
    pub engine: Arc<ProfileEngine>,
    pub scan: Mutex<Option<Arc<AnalyzedScan>>>,
    pub scanning: Mutex<bool>,
}

impl AppState {
    pub fn new(engine: ProfileEngine) -> Self {
        Self {
            engine: Arc::new(engine),
            scan: Mutex::new(None),
            scanning: Mutex::new(false),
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
